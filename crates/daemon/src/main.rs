//! `siliconfand [--socket PATH] [--config PATH]` — sensor and fan service.
//! `siliconfand --restore-auto` — hand the fan back to Apple and exit (systemd ExecStopPost,
//! the macOS uninstaller).
//! `siliconfand --guard <daemon pid> [--guard-lock PATH]` — the macOS guard (see `guard.rs`);
//! started by the daemon itself, never by hand.
use std::path::PathBuf;

use siliconfan_daemon::auth;
use siliconfan_daemon::platform::{DEFAULT_CONFIG, DEFAULT_SOCKET};
use siliconfan_daemon::server::Daemon;

fn arg(args: &[String], name: &str, default: &str) -> PathBuf {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(default))
}

#[cfg(target_os = "linux")]
mod os {
    use std::path::Path;
    use std::sync::Arc;

    use siliconfan_backend_linux::{fan, LinuxBackend};
    use siliconfan_core::backend::Backend;
    use siliconfan_core::fan::FanDevice;
    use siliconfan_daemon::notify::sd_notify;
    use siliconfan_daemon::server::{Daemon, FanSetup, Options};

    const HWMON: &str = "/sys/class/hwmon";

    pub fn restore_auto() -> Result<(), String> {
        fan::restore_apple(Path::new(HWMON)).map_err(|e| e.to_string())
    }

    pub fn backend() -> Box<dyn Backend> {
        Box::new(LinuxBackend::new("/sys".into(), "/proc".into()))
    }

    pub fn options() -> Options {
        Options {
            fan: Some(FanSetup::new(|| {
                fan::find_fans(Path::new(HWMON)).map(|fans| fans.into_iter().map(|f| Box::new(f) as Box<dyn FanDevice>).collect())
            })),
            notify: Arc::new(sd_notify),
            ..Default::default()
        }
    }

    /// The taskbar widget's read-only D-Bus feed, in the background (retries, reconnects).
    /// Sensors and fan control never depend on the bus.
    pub fn extras(daemon: &Daemon) -> Vec<tokio::task::JoinHandle<()>> {
        vec![tokio::spawn(siliconfan_daemon::dbus::serve_forever(daemon.snapshot_source(), std::time::Duration::from_secs(5)))]
    }
}

#[cfg(target_os = "macos")]
mod os {
    use siliconfan_core::backend::Backend;
    use siliconfan_core::fan::FanDevice;
    use siliconfan_daemon::server::{Daemon, FanSetup, Options};

    pub fn restore_auto() -> Result<(), String> {
        siliconfan_backend_macos::fan::restore_apple_system().map_err(|e| e.to_string())
    }

    pub fn backend() -> Box<dyn Backend> {
        Box::new(siliconfan_backend_macos::new_system())
    }

    /// Before the fan is taken: clear any old guard, start ours, and hand back on panic.
    /// The heartbeat rides on the sample loop's per-tick `WATCHDOG=1` notification.
    pub fn options() -> Options {
        use siliconfan_daemon::guard;
        let hand_back = || {
            let _ = siliconfan_backend_macos::fan::restore_apple_system();
        };
        let lock = std::path::Path::new(guard::GUARD_LOCK);
        if let Some(dir) = lock.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match guard::clear_old_guard(lock, guard::LOCK_WAIT, hand_back) {
            Ok(guard::OldGuard::Killed(pid)) => eprintln!("siliconfand: old guard {pid} was stuck; killed it and handed the fan back"),
            Ok(guard::OldGuard::Stuck(pid)) => eprintln!("siliconfand: process {pid} holds the guard lock and is not siliconfand; fan handed back"),
            Ok(_) => {}
            Err(e) => eprintln!("siliconfand: guard lock: {e}"),
        }
        guard::install_panic_hook(hand_back);
        let spawned = std::env::current_exe().and_then(|exe| guard::spawn_guard(&exe, lock));
        let notify: siliconfan_daemon::server::Notify = match spawned {
            Ok((child, hb)) => {
                let g = guard::GuardHandle::new(child, hb);
                std::sync::Arc::new(move |m: &str| {
                    // A dead guard means a later crash or hang would leave the fan where it is:
                    // hand back and exit, so launchd restarts the daemon and a new guard.
                    if m == "WATCHDOG=1" && !g.alive() {
                        eprintln!("siliconfand: the guard is gone; handing the fan back and restarting");
                        hand_back();
                        std::process::exit(1);
                    }
                })
            }
            Err(e) => {
                // Without a guard a crash leaves the fan as it was; refuse to take it.
                eprintln!("siliconfand: cannot start the guard ({e}); monitor-only");
                return Options { fan: None, no_fan_reason: format!("guard process failed to start: {e}"), ..Default::default() };
            }
        };
        Options {
            fan: Some(FanSetup::new(|| {
                siliconfan_backend_macos::fan::find_system_fans()
                    .map(|fans| fans.into_iter().map(|f| Box::new(f) as Box<dyn FanDevice>).collect())
            })),
            notify,
            ..Default::default()
        }
    }

    pub fn extras(_daemon: &Daemon) -> Vec<tokio::task::JoinHandle<()>> {
        Vec::new()
    }
}

fn restore_auto() -> ! {
    match os::restore_auto() {
        Ok(()) => println!("siliconfand: fan handed back to Apple"),
        // No writable fan means nothing of ours can be holding it.
        Err(e) => println!("siliconfand: nothing to restore ({e})"),
    }
    std::process::exit(0)
}

fn run_guard(args: &[String]) -> ! {
    use siliconfan_daemon::guard;
    let pid: i32 = args.get(2).and_then(|p| p.parse().ok()).unwrap_or(0);
    // kill(0 or -1, …) would hit our own group or every process: never watch such a "daemon".
    if pid <= 1 {
        eprintln!("siliconfand guard: needs the daemon's pid (got {:?})", args.get(2));
        std::process::exit(2)
    }
    let lock = arg(args, "--guard-lock", guard::GUARD_LOCK);
    match guard::run_guard(&lock, pid, || {
        if let Err(e) = os::restore_auto() {
            eprintln!("siliconfand guard: nothing to restore ({e})");
        }
    }) {
        Ok(exit) => {
            eprintln!("siliconfand guard: {exit:?}; hand-back done");
            std::process::exit(0)
        }
        Err(e) => {
            eprintln!("siliconfand guard: cannot take {}: {e}", lock.display());
            std::process::exit(1)
        }
    }
}

fn main() {
    // A parent can hand us SIGTERM/SIGHUP/SIGINT blocked (a root shell from macOS's admin
    // dialog does), and a blocked signal never reaches the handlers below: the daemon would
    // only stop by SIGKILL, without its own hand-back. Unblock them before the runtime's
    // threads exist, since they inherit this thread's mask.
    let mut stop = nix::sys::signal::SigSet::empty();
    for sig in [nix::sys::signal::Signal::SIGTERM, nix::sys::signal::Signal::SIGHUP, nix::sys::signal::Signal::SIGINT] {
        stop.add(sig);
    }
    let _ = nix::sys::signal::pthread_sigmask(nix::sys::signal::SigmaskHow::SIG_UNBLOCK, Some(&stop), None);
    tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime").block_on(run());
}

async fn run() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--restore-auto") {
        restore_auto();
    }
    if args.get(1).map(String::as_str) == Some("--guard") {
        run_guard(&args);
    }
    let socket = arg(&args, "--socket", DEFAULT_SOCKET);
    let config = arg(&args, "--config", DEFAULT_CONFIG);
    let mut daemon = match Daemon::start_opts(os::backend(), &socket, &config, std::sync::Arc::new(auth::may_write), os::options()) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("siliconfand: cannot start on {}: {e}", socket.display());
            std::process::exit(1);
        }
    };
    eprintln!("siliconfand: listening on {}", socket.display());
    let extras = os::extras(&daemon);

    use tokio::signal::unix::{signal, SignalKind};
    let mut term = signal(SignalKind::terminate()).expect("SIGTERM handler");
    let mut hup = signal(SignalKind::hangup()).expect("SIGHUP handler");
    let failed = tokio::select! {
        _ = term.recv() => false,
        _ = hup.recv() => false,
        _ = tokio::signal::ctrl_c() => false,
        _ = daemon.wait() => true,
    };
    for t in extras {
        t.abort();
    }
    drop(daemon);
    eprintln!("siliconfand: stopped");
    if failed {
        std::process::exit(1);
    }
}
