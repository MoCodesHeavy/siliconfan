//! Minimal systemd `sd_notify` (READY=1, WATCHDOG=1) without extra dependencies.
use std::os::unix::net::UnixDatagram;

/// Sends `msg` to `$NOTIFY_SOCKET` if set (supports abstract `@` sockets). Errors are ignored.
pub fn sd_notify(msg: &str) {
    let Ok(path) = std::env::var("NOTIFY_SOCKET") else { return };
    let Ok(sock) = UnixDatagram::unbound() else { return };
    if let Some(name) = path.strip_prefix('@') {
        use std::os::linux::net::SocketAddrExt;
        if let Ok(addr) = std::os::unix::net::SocketAddr::from_abstract_name(name.as_bytes()) {
            let _ = sock.send_to_addr(msg.as_bytes(), &addr);
        }
    } else {
        let _ = sock.send_to(msg.as_bytes(), &path);
    }
}
