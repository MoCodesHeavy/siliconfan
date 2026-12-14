//! Newline-JSON client for the daemon socket, with an auto-reconnecting subscription.
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use siliconfan_core::ipc::{Request, Response};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::sync::mpsc;

#[derive(Clone, PartialEq, Debug)]
pub enum Event {
    Connected,
    Metrics(Response),
    Disconnected(String),
}

/// A request the daemon hasn't answered in this long counts as failed (it may be wedged).
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
/// No metrics for this long on a subscription means the daemon is stuck: reconnect.
pub const STREAM_TIMEOUT: Duration = Duration::from_secs(10);

pub struct Client {
    path: PathBuf,
    timeout: Duration,
}

impl Client {
    pub fn new(path: impl Into<PathBuf>) -> Client {
        Client::with_timeout(path, REQUEST_TIMEOUT)
    }

    pub fn with_timeout(path: impl Into<PathBuf>, timeout: Duration) -> Client {
        Client { path: path.into(), timeout }
    }

    /// One request on a fresh connection; `TimedOut` if the daemon doesn't answer in time.
    pub async fn request(&self, req: &Request) -> io::Result<Response> {
        tokio::time::timeout(self.timeout, self.request_inner(req))
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "siliconfand didn't answer"))?
    }

    async fn request_inner(&self, req: &Request) -> io::Result<Response> {
        let (r, mut w) = UnixStream::connect(&self.path).await?.into_split();
        let line = serde_json::to_string(req).map_err(io::Error::other)?;
        w.write_all(format!("{line}\n").as_bytes()).await?;
        let reply = BufReader::new(r)
            .lines()
            .next_line()
            .await?
            .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "daemon closed the connection"))?;
        serde_json::from_str(&reply).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }
}

/// Streams daemon metrics. Reconnects every `retry` after any failure, forever, until the
/// receiver is dropped. Must be called inside a tokio runtime.
pub fn subscribe(path: PathBuf, retry: Duration) -> mpsc::Receiver<Event> {
    subscribe_with(path, retry, STREAM_TIMEOUT)
}

/// Like `subscribe`, with a custom silence timeout.
pub fn subscribe_with(path: PathBuf, retry: Duration, silence: Duration) -> mpsc::Receiver<Event> {
    let (tx, rx) = mpsc::channel(64);
    tokio::spawn(async move {
        loop {
            let reason = match stream(&path, &tx, silence).await {
                Ok(()) => "daemon closed the connection".to_string(),
                Err(e) => e.to_string(),
            };
            if tx.send(Event::Disconnected(reason)).await.is_err() {
                return;
            }
            tokio::time::sleep(retry).await;
        }
    });
    rx
}

async fn stream(path: &PathBuf, tx: &mpsc::Sender<Event>, silence: Duration) -> io::Result<()> {
    let (r, mut w) = UnixStream::connect(path).await?.into_split();
    let sub = serde_json::to_string(&Request::Subscribe).map_err(io::Error::other)?;
    w.write_all(format!("{sub}\n").as_bytes()).await?;
    let closed = || io::Error::other("app closed");
    tx.send(Event::Connected).await.map_err(|_| closed())?;
    let mut lines = BufReader::new(r).lines();
    loop {
        let next = tokio::time::timeout(silence, lines.next_line())
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "siliconfand stopped sending data"))?;
        let Some(line) = next? else { break };
        match serde_json::from_str::<Response>(&line) {
            Ok(m @ Response::Metrics { .. }) => tx.send(Event::Metrics(m)).await.map_err(|_| closed())?,
            Ok(_) => {}
            Err(e) => return Err(io::Error::new(io::ErrorKind::InvalidData, e)),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use siliconfan_core::config::Config;
    use tokio::io::{AsyncBufReadExt, BufReader};
    use tokio::net::UnixListener;

    async fn recv(rx: &mut mpsc::Receiver<Event>) -> Event {
        tokio::time::timeout(Duration::from_secs(2), rx.recv()).await.expect("timed out").expect("closed")
    }

    #[tokio::test]
    async fn request_roundtrip() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("s.sock");
        let l = UnixListener::bind(&p).unwrap();
        tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            let (r, mut w) = s.into_split();
            let line = BufReader::new(r).lines().next_line().await.unwrap().unwrap();
            assert_eq!(serde_json::from_str::<Request>(&line).unwrap(), Request::GetConfig);
            let reply = serde_json::to_string(&Response::Config { config: Config::default() }).unwrap();
            w.write_all(format!("{reply}\n").as_bytes()).await.unwrap();
        });
        let r = Client::new(&p).request(&Request::GetConfig).await.unwrap();
        assert_eq!(r, Response::Config { config: Config::default() });
    }

    /// Serves one Metrics line to one subscriber, then closes.
    async fn serve_once(l: UnixListener) {
        let (s, _) = l.accept().await.unwrap();
        let (r, mut w) = s.into_split();
        let line = BufReader::new(r).lines().next_line().await.unwrap().unwrap();
        assert_eq!(serde_json::from_str::<Request>(&line).unwrap(), Request::Subscribe);
        let m = r#"{"type":"metrics","t":7,"info":[],"samples":[],"status":{"state":"auto"}}"#;
        w.write_all(format!("{m}\n").as_bytes()).await.unwrap();
    }

    #[tokio::test]
    async fn reconnects_after_server_restart() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("s.sock");
        let l = UnixListener::bind(&p).unwrap();
        let mut rx = subscribe(p.clone(), Duration::from_millis(100));
        serve_once(l).await;
        assert_eq!(recv(&mut rx).await, Event::Connected);
        assert!(matches!(recv(&mut rx).await, Event::Metrics(Response::Metrics { t: 7, .. })));
        assert!(matches!(recv(&mut rx).await, Event::Disconnected(_)));
        std::fs::remove_file(&p).unwrap();
        let l = UnixListener::bind(&p).unwrap();
        tokio::spawn(serve_once(l));
        loop {
            match recv(&mut rx).await {
                Event::Connected => break,
                Event::Disconnected(_) => continue,
                other => panic!("{other:?}"),
            }
        }
    }

    #[tokio::test]
    async fn no_server_reports_disconnected() {
        let t = tempfile::tempdir().unwrap();
        let mut rx = subscribe(t.path().join("missing.sock"), Duration::from_millis(100));
        assert!(matches!(recv(&mut rx).await, Event::Disconnected(_)));
    }

    /// Accepts and reads, but never answers (a wedged daemon).
    async fn silent(l: UnixListener) {
        let (s, _) = l.accept().await.unwrap();
        let (r, _w) = s.into_split();
        let _ = BufReader::new(r).lines().next_line().await;
        tokio::time::sleep(Duration::from_secs(30)).await;
    }

    #[tokio::test]
    async fn request_times_out_when_daemon_never_answers() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("s.sock");
        tokio::spawn(silent(UnixListener::bind(&p).unwrap()));
        let started = std::time::Instant::now();
        let e = Client::with_timeout(&p, Duration::from_millis(200)).request(&Request::GetConfig).await.unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[tokio::test]
    async fn silent_subscription_reports_disconnected() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("s.sock");
        tokio::spawn(silent(UnixListener::bind(&p).unwrap()));
        let mut rx = subscribe_with(p.clone(), Duration::from_millis(100), Duration::from_millis(200));
        assert_eq!(recv(&mut rx).await, Event::Connected);
        assert!(matches!(recv(&mut rx).await, Event::Disconnected(_)));
    }
}
