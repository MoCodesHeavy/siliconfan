//! `siliconfanctl [--socket PATH] status | metrics | mode auto|custom | history <id> [--since SECONDS_AGO] | config`
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::{SystemTime, UNIX_EPOCH};

use siliconfan_core::config::Mode;
use siliconfan_core::ipc::{Request, Response, Status};
use siliconfan_daemon::format::{format_fan_status, format_value};

const USAGE: &str =
    "usage: siliconfanctl [--socket PATH] status | metrics | mode auto|custom | history <id> [--since SECONDS_AGO] | config | sysinfo";
pub const DEFAULT_SOCKET: &str = siliconfan_daemon::platform::DEFAULT_SOCKET;

/// println! that exits quietly when stdout is closed (e.g. `| head`).
macro_rules! out {
    ($($t:tt)*) => {{
        use std::io::Write as _;
        if writeln!(std::io::stdout(), $($t)*).is_err() {
            std::process::exit(0);
        }
    }};
}

fn status_line(s: &Status) -> String {
    match s {
        Status::MonitorOnly { reason } => format!("monitor-only: {reason}"),
        Status::Auto => "auto (Apple in charge)".into(),
        Status::Controlling => "controlling (SiliconFan curves)".into(),
    }
}

fn show_status(socket: &str) -> Result<(), String> {
    match call(socket, &Request::GetMetrics)? {
        Response::Metrics { status, fans, .. } => {
            out!("status: {}", status_line(&status));
            for f in &fans {
                if fans.len() > 1 {
                    out!("  fan {}:", f.index + 1);
                }
                for l in format_fan_status(f) {
                    out!("  {l}");
                }
            }
            Ok(())
        }
        other => Err(format!("unexpected reply: {other:?}")),
    }
}

fn call(socket: &str, req: &Request) -> Result<Response, String> {
    let mut s = UnixStream::connect(socket).map_err(|e| format!("cannot connect to {socket}: {e} (is siliconfand running?)"))?;
    let mut line = serde_json::to_string(req).map_err(|e| e.to_string())?;
    line.push('\n');
    s.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
    let mut reply = String::new();
    BufReader::new(s).read_line(&mut reply).map_err(|e| e.to_string())?;
    serde_json::from_str(&reply).map_err(|e| format!("bad reply: {e}"))
}

fn run(args: &[String]) -> Result<(), String> {
    let mut args = args.to_vec();
    let mut socket = DEFAULT_SOCKET.to_string();
    if let Some(i) = args.iter().position(|a| a == "--socket") {
        socket = args.get(i + 1).cloned().ok_or(USAGE)?;
        args.drain(i..=i + 1);
    }
    match args.first().map(String::as_str) {
        Some("status") => show_status(&socket),
        Some("mode") => {
            let mode = match args.get(1).map(String::as_str) {
                Some("auto") => Mode::Auto,
                Some("custom") => Mode::Custom,
                _ => return Err(USAGE.into()),
            };
            let Response::Config { mut config } = call(&socket, &Request::GetConfig)? else {
                return Err("unexpected reply to get_config".into());
            };
            config.mode = mode;
            match call(&socket, &Request::SetConfig { config })? {
                Response::Ok => {
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                    show_status(&socket)
                }
                Response::Error { message } => Err(message),
                other => Err(format!("unexpected reply: {other:?}")),
            }
        }
        Some("metrics") => match call(&socket, &Request::GetMetrics)? {
            Response::Metrics { info, samples, status, .. } => {
                out!("status: {}", status_line(&status));
                let mut info = info;
                info.sort_by_key(|i| format!("{:?}", i.group));
                for i in info {
                    let v = samples.iter().find(|s| s.id == i.id).map(|s| format_value(s.value, i.unit)).unwrap_or("-".into());
                    out!("{:<12} {:<44} {:>12}", format!("{:?}", i.group), i.label, v);
                }
                Ok(())
            }
            other => Err(format!("unexpected reply: {other:?}")),
        },
        Some("history") => {
            let id = args.get(1).ok_or(USAGE)?.clone();
            let ago: u64 = match args.iter().position(|a| a == "--since") {
                Some(i) => args.get(i + 1).and_then(|s| s.parse().ok()).ok_or(USAGE)?,
                None => 3600,
            };
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            match call(&socket, &Request::GetHistory { id, since: now.saturating_sub(ago) })? {
                Response::History { points, .. } => {
                    for (t, v) in points {
                        out!("{t}\t{v}");
                    }
                    Ok(())
                }
                other => Err(format!("unexpected reply: {other:?}")),
            }
        }
        Some("sysinfo") => match call(&socket, &Request::GetSystemInfo)? {
            Response::SystemInfo { info } => {
                let opt = |o: &Option<String>| o.clone().unwrap_or_else(|| "?".into());
                if let Some(c) = &info.chip {
                    out!("chip:     {} · {} {}", c.name, opt(&info.soc).to_uppercase(), c.codename.clone().unwrap_or_default());
                    if let (Some(p), Some(t)) = (&c.process, c.transistors_b) {
                        out!("          {p} · {t} B transistors");
                    }
                } else {
                    out!("chip:     {}", opt(&info.soc));
                }
                out!("board:    {} ({})", info.board_facts.as_ref().map_or("?".into(), |b| b.model.clone()), opt(&info.board));
                for c in &info.clusters {
                    out!("cluster:  {} ×{} ({:?}) max {:.0} MHz", c.name.clone().unwrap_or_else(|| format!("{:?}", c.core_type)), c.cpus.len(), c.core_type, c.max_mhz);
                }
                if let Some(g) = &info.gpu {
                    out!("gpu:      {} · {} cores · max {} MHz", opt(&g.generation), g.cores.map_or("?".into(), |n| n.to_string()), g.max_mhz.map_or("?".into(), |m| format!("{m:.0}")));
                }
                if let Some(a) = &info.ane {
                    out!("ane:      {}-core · {} TOPS", a.cores, a.tops);
                }
                let m = &info.memory;
                out!("memory:   {:.1} GiB · {} · {}-bit · {} GB/s", m.total_bytes.unwrap_or(0) as f64 / (1u64 << 30) as f64, opt(&m.kind), m.bus_bits.unwrap_or(0), m.peak_gbs.unwrap_or(0.0));
                Ok(())
            }
            other => Err(format!("unexpected reply: {other:?}")),
        },
        Some("config") => match call(&socket, &Request::GetConfig)? {
            Response::Config { config } => {
                out!("{}", toml::to_string_pretty(&config).map_err(|e| e.to_string())?);
                Ok(())
            }
            other => Err(format!("unexpected reply: {other:?}")),
        },
        _ => Err(USAGE.into()),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&args) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
