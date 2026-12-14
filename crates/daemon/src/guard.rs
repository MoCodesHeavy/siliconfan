//! The macOS guard process: stands in for systemd's watchdog and `ExecStopPost`.
//!
//! The daemon starts `siliconfand --guard <pid>` with a pipe on its stdin and writes one byte
//! per sample tick. When the pipe closes (the daemon died, any cause) the guard hands every fan
//! back to Apple; when no byte comes for [`HEARTBEAT_TIMEOUT`] (the daemon hung) it kills the
//! daemon first. The guard holds [`GUARD_LOCK`] while alive, so a new daemon can wait for an
//! old guard to finish before it takes the fan. Plain Unix: tested on Linux, used on macOS.

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::path::Path;
use std::sync::Once;
use std::time::{Duration, Instant};

use nix::errno::Errno;
use nix::fcntl::{fcntl, FcntlArg, Flock, FlockArg, OFlag};
use nix::poll::{poll, PollFd, PollFlags, PollTimeout};
use nix::sys::signal::{kill, Signal};
use nix::unistd::Pid;

/// No heartbeat for this long → the daemon is hung.
pub const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(10);
/// The first heartbeat comes after the first full discovery (every SMC key, one by one), so
/// it gets longer. The fan is not taken before that first tick.
pub const STARTUP_TIMEOUT: Duration = Duration::from_secs(60);
/// How long `spawn_guard` waits for the guard to confirm it holds the lock.
const CONFIRM_WAIT: Duration = Duration::from_secs(3);
/// How long a new daemon waits for an old guard to let go of the lock.
pub const LOCK_WAIT: Duration = Duration::from_secs(5);
pub const GUARD_LOCK: &str = "/var/run/siliconfan/guard.lock";

#[derive(Debug, PartialEq, Eq)]
pub enum GuardExit {
    /// The pipe closed: the daemon exited or crashed.
    DaemonGone,
    /// No heartbeat in time; the daemon was killed.
    DaemonHung,
}

/// Guard side: reads heartbeats from `beats` until the pipe closes or a wait passes with none
/// (`first` for the first beat, `timeout` after), then calls `kill_daemon`. The caller hands
/// every fan back afterwards.
pub fn watch(mut beats: File, first: Duration, timeout: Duration, kill_daemon: impl FnOnce()) -> GuardExit {
    let mut last = Instant::now();
    let mut wait = first;
    let mut buf = [0u8; 64];
    loop {
        let left = wait.saturating_sub(last.elapsed());
        let ms = PollTimeout::try_from(left.as_millis().min(i32::MAX as u128) as i32).unwrap_or(PollTimeout::MAX);
        let mut fds = [PollFd::new(beats.as_fd(), PollFlags::POLLIN)];
        match poll(&mut fds, ms) {
            Ok(0) => {
                kill_daemon();
                return GuardExit::DaemonHung;
            }
            Ok(_) => match beats.read(&mut buf) {
                Ok(0) => return GuardExit::DaemonGone,
                Ok(_) => {
                    last = Instant::now();
                    wait = timeout;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return GuardExit::DaemonGone,
            },
            Err(Errno::EINTR) => {}
            Err(_) => return GuardExit::DaemonGone,
        }
    }
}

/// Daemon side: the pipe's write end. `beat` never blocks.
pub struct Heartbeat {
    pipe: File,
}

impl Heartbeat {
    pub fn new(pipe: impl Into<OwnedFd>) -> io::Result<Heartbeat> {
        let pipe = File::from(pipe.into());
        let flags = OFlag::from_bits_truncate(fcntl(pipe.as_raw_fd(), FcntlArg::F_GETFL)?);
        fcntl(pipe.as_raw_fd(), FcntlArg::F_SETFL(flags | OFlag::O_NONBLOCK))?;
        Ok(Heartbeat { pipe })
    }

    /// False when the guard is gone (the pipe is closed). A full pipe still counts as alive.
    pub fn beat(&self) -> bool {
        match (&self.pipe).write(&[1]) {
            Ok(n) => n <= 1, // one byte (0 only if the kernel took nothing; still alive)
            Err(e) => matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted),
        }
    }
}

/// The guard's exclusive lock on [`GUARD_LOCK`], holding its pid; released on drop or exit.
pub struct GuardLock {
    _lock: Flock<File>,
}

impl GuardLock {
    /// Fails if another process holds the lock.
    pub fn take(path: &Path) -> io::Result<GuardLock> {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        // Root-only: anyone who can open the file can flock it and stall a new daemon.
        let f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).open(path)?;
        f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        let mut lock = Flock::lock(f, FlockArg::LockExclusiveNonblock).map_err(|(_, e)| io::Error::from(e))?;
        lock.set_len(0)?;
        writeln!(&mut *lock, "{}", std::process::id())?;
        Ok(GuardLock { _lock: lock })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum OldGuard {
    /// No lock file: no guard ever ran.
    None,
    /// The lock was (or became) free within the wait.
    Cleared,
    /// Still held after the wait: this pid (an old guard) was killed and the fans handed back.
    Killed(i32),
    /// Still held after the wait by a process that is not `siliconfand`: not killed; the fans
    /// were handed back, and the new guard will fail to start (so no fan control).
    Stuck(i32),
}

/// Is this process name or path `siliconfand`?
pub fn is_guard_name(name: &str) -> bool {
    name.trim().rsplit('/').next() == Some("siliconfand")
}

/// The process's command name (`ps -o comm=`: a path on macOS, a short name on Linux).
fn process_name(pid: i32) -> Option<String> {
    let out = std::process::Command::new("ps").args(["-p", &pid.to_string(), "-o", "comm="]).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Daemon side, before taking the fan: waits up to `wait` for an old guard to release the lock.
/// If it doesn't, kills the pid in the file (SIGKILL) if that is a `siliconfand`, waits briefly
/// for the lock to free, and calls `hand_back` so the old guard's half-done hand-back can't undo
/// the new daemon.
pub fn clear_old_guard(path: &Path, wait: Duration, hand_back: impl FnOnce()) -> io::Result<OldGuard> {
    let mut f = match std::fs::OpenOptions::new().read(true).write(true).open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(OldGuard::None),
        Err(e) => return Err(e),
    };
    let deadline = Instant::now() + wait;
    loop {
        match Flock::lock(f, FlockArg::LockExclusiveNonblock) {
            Ok(_free) => return Ok(OldGuard::Cleared),
            Err((back, Errno::EWOULDBLOCK)) => f = back,
            Err((_, e)) => return Err(e.into()),
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let pid: i32 = std::fs::read_to_string(path)?.trim().parse().unwrap_or(0);
    let ours = pid > 1 && pid as u32 != std::process::id() && process_name(pid).is_some_and(|n| is_guard_name(&n));
    if !ours {
        hand_back();
        return Ok(OldGuard::Stuck(pid));
    }
    {
        let _ = kill(Pid::from_raw(pid), Signal::SIGKILL);
        let free_by = Instant::now() + Duration::from_secs(1);
        while Instant::now() < free_by {
            match Flock::lock(f, FlockArg::LockExclusiveNonblock) {
                Ok(_free) => break,
                Err((back, _)) => f = back,
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    hand_back();
    Ok(OldGuard::Killed(pid))
}

/// On panic: hand the fans back (once), print the panic as usual, then abort (launchd restarts).
pub fn install_panic_hook(hand_back: impl Fn() + Send + Sync + 'static) {
    let default = std::panic::take_hook();
    let once = Once::new();
    std::panic::set_hook(Box::new(move |info| {
        once.call_once(&hand_back);
        default(info);
        std::process::abort();
    }));
}

/// Starts `exe --guard <our pid> --guard-lock <lock>` with a heartbeat pipe on its stdin, and
/// returns only once the guard confirms (one byte on its stdout) that it holds the lock. The
/// guard calls `setsid()` itself, so launchd's process-group kill of the daemon doesn't take it
/// along. Any failure is an error: the daemon must then not take the fan.
pub fn spawn_guard(exe: &Path, lock: &Path) -> io::Result<(std::process::Child, Heartbeat)> {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    let (r, w) = std::io::pipe()?;
    let mut child = std::process::Command::new(exe)
        // Its own process group from the first instruction: a group kill of the daemon (launchd,
        // Ctrl-C by hand) can't take it along before its own setsid() runs.
        .process_group(0)
        .arg("--guard")
        .arg(std::process::id().to_string())
        .arg("--guard-lock")
        .arg(lock)
        .stdin(r)
        .stdout(Stdio::piped())
        .spawn()?;
    let confirmed = {
        let out = child.stdout.as_mut().expect("piped");
        let mut fds = [PollFd::new(out.as_fd(), PollFlags::POLLIN)];
        let ms = PollTimeout::try_from(CONFIRM_WAIT.as_millis() as i32).unwrap_or(PollTimeout::MAX);
        let mut b = [0u8; 1];
        matches!(poll(&mut fds, ms), Ok(n) if n > 0) && matches!(out.read(&mut b), Ok(1)) && b[0] == b'R'
    };
    if !confirmed {
        let _ = child.kill();
        let _ = child.wait();
        return Err(io::Error::other("the guard did not confirm it holds its lock"));
    }
    Ok((child, Heartbeat::new(w)?))
}

/// The daemon's view of its guard: `alive` beats and checks the guard process is still there.
pub struct GuardHandle {
    child: std::sync::Mutex<std::process::Child>,
    heartbeat: Heartbeat,
}

impl GuardHandle {
    pub fn new(child: std::process::Child, heartbeat: Heartbeat) -> GuardHandle {
        GuardHandle { child: std::sync::Mutex::new(child), heartbeat }
    }

    /// One heartbeat; false once the guard has exited (the daemon must then hand back and stop).
    pub fn alive(&self) -> bool {
        let beat = self.heartbeat.beat();
        let running = matches!(self.child.lock().map(|mut c| c.try_wait()), Ok(Ok(None)));
        beat && running
    }
}

/// The `--guard` process: leaves the daemon's session, takes the lock, watches stdin, then
/// hands every fan back. Returns how the daemon ended.
pub fn run_guard(lock: &Path, daemon: i32, hand_back: impl FnOnce()) -> io::Result<GuardExit> {
    let _ = nix::unistd::setsid();
    let _lock = GuardLock::take(lock)?;
    // Tell the daemon we hold the lock (it waits for this before taking the fan).
    let mut out = std::io::stdout();
    out.write_all(b"R")?;
    out.flush()?;
    let stdin = File::from(std::io::stdin().as_fd().try_clone_to_owned()?);
    let exit = watch(stdin, STARTUP_TIMEOUT, HEARTBEAT_TIMEOUT, || {
        let _ = kill(Pid::from_raw(daemon), Signal::SIGKILL);
    });
    hand_back();
    Ok(exit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Instant;

    fn pipe() -> (std::fs::File, std::fs::File) {
        let (r, w) = std::io::pipe().unwrap();
        (std::fs::File::from(std::os::fd::OwnedFd::from(r)), std::fs::File::from(std::os::fd::OwnedFd::from(w)))
    }

    #[test]
    fn pipe_close_means_daemon_gone() {
        let (r, mut w) = pipe();
        w.write_all(b"..").unwrap();
        drop(w);
        let killed = AtomicUsize::new(0);
        let t = Instant::now();
        let exit = watch(r, Duration::from_secs(5), Duration::from_secs(5), || {
            killed.fetch_add(1, Ordering::SeqCst);
        });
        assert_eq!(exit, GuardExit::DaemonGone);
        assert!(t.elapsed() < Duration::from_secs(1));
        assert_eq!(killed.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn silence_means_hung() {
        let (r, _w) = pipe();
        let killed = AtomicUsize::new(0);
        let exit = watch(r, Duration::from_millis(200), Duration::from_millis(200), || {
            killed.fetch_add(1, Ordering::SeqCst);
        });
        assert_eq!(exit, GuardExit::DaemonHung);
        assert_eq!(killed.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn beats_keep_it_alive() {
        let (r, w) = pipe();
        let hb = Heartbeat::new(w).unwrap();
        let beater = std::thread::spawn(move || {
            for _ in 0..10 {
                hb.beat();
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let exit = watch(r, Duration::from_millis(200), Duration::from_millis(200), || panic!("not hung"));
        beater.join().unwrap();
        assert_eq!(exit, GuardExit::DaemonGone);
    }

    #[test]
    fn slow_start_is_not_a_hang() {
        let (r, w) = pipe();
        let hb = Heartbeat::new(w).unwrap();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400)); // a long first discovery
            hb.beat();
            std::thread::sleep(Duration::from_millis(50));
        });
        let exit = watch(r, Duration::from_secs(2), Duration::from_millis(200), || panic!("not hung"));
        t.join().unwrap();
        assert_eq!(exit, GuardExit::DaemonGone);
        assert!(STARTUP_TIMEOUT >= Duration::from_secs(60));
    }

    #[test]
    fn beat_reports_a_dead_guard() {
        let (r, w) = pipe();
        let hb = Heartbeat::new(w).unwrap();
        assert!(hb.beat());
        drop(r);
        // macOS has no pipe2: a process another test spawns in that instant can inherit the
        // read end until it execs (close-on-exec is set by a separate fcntl). Give it a moment.
        let t = Instant::now();
        while hb.beat() {
            assert!(t.elapsed() < Duration::from_secs(3), "EPIPE means the guard is gone");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn beat_never_blocks_on_a_full_pipe() {
        let (_r, w) = pipe();
        let hb = Heartbeat::new(w).unwrap();
        let t = Instant::now();
        for _ in 0..200_000 {
            assert!(hb.beat(), "a full pipe still counts as alive");
        }
        assert!(t.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn lock_holds_pid() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("guard.lock");
        let lock = GuardLock::take(&p).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap().trim(), std::process::id().to_string());
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600, "only root may open it");
        assert!(GuardLock::take(&p).is_err(), "second taker refused while held");
        drop(lock);
        assert!(GuardLock::take(&p).is_ok());
    }

    #[test]
    fn no_lock_file_is_none() {
        let d = tempfile::tempdir().unwrap();
        let r = clear_old_guard(&d.path().join("guard.lock"), Duration::from_millis(100), || panic!("no hand-back")).unwrap();
        assert_eq!(r, OldGuard::None);
    }

    #[test]
    fn waits_for_old_guard_lock() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("guard.lock");
        let lock = GuardLock::take(&p).unwrap();
        let holder = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(lock);
        });
        let t = Instant::now();
        let r = clear_old_guard(&p, LOCK_WAIT, || panic!("no hand-back")).unwrap();
        holder.join().unwrap();
        assert_eq!(r, OldGuard::Cleared);
        assert!(t.elapsed() >= Duration::from_millis(250));
        assert_eq!(LOCK_WAIT, Duration::from_secs(5));
    }

    #[test]
    fn never_kills_a_holder_that_is_not_a_guard() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("guard.lock");
        // Another process (not siliconfand) holds the lock. python3's fcntl.flock is the same BSD
        // lock as nix's Flock and exists on both Fedora and macOS (flock(1) is Linux-only).
        let mut holder = std::process::Command::new("python3")
            .args(["-I", "-c", "import fcntl,sys,time; f=open(sys.argv[1],'a'); fcntl.flock(f,fcntl.LOCK_EX); time.sleep(5)"])
            .arg(&p)
            .spawn()
            .unwrap();
        let pid = holder.id() as i32;
        let t = Instant::now();
        while !p.exists() || GuardLock::take(&p).map(drop).is_ok() {
            assert!(t.elapsed() < Duration::from_secs(3), "flock never took the lock");
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::write(&p, format!("{pid}\n")).unwrap();
        let handed = Arc::new(AtomicUsize::new(0));
        let h = handed.clone();
        let r = clear_old_guard(&p, Duration::from_millis(300), move || {
            h.fetch_add(1, Ordering::SeqCst);
        })
        .unwrap();
        assert_eq!(r, OldGuard::Stuck(pid));
        assert_eq!(handed.load(Ordering::SeqCst), 1, "hands back even so");
        assert!(holder.try_wait().unwrap().is_none(), "a process that isn't siliconfand is never killed");
        let _ = holder.kill();
        let _ = holder.wait();
    }

    #[test]
    fn guard_names() {
        assert!(is_guard_name("siliconfand"));
        assert!(is_guard_name("/Library/PrivilegedHelperTools/siliconfand"));
        assert!(!is_guard_name("flock"));
        assert!(!is_guard_name("/usr/bin/siliconfandx"));
    }

    #[test]
    fn panic_hook_hands_back() {
        const FLAG: &str = "SILICONFAN_PANIC_HOOK_CHILD";
        let d = tempfile::tempdir().unwrap();
        let marker = d.path().join("handed-back");
        if let Ok(path) = std::env::var(FLAG) {
            install_panic_hook(move || {
                std::fs::write(&path, b"yes").unwrap();
            });
            panic!("test panic");
        }
        let exe = std::env::current_exe().unwrap();
        let out = std::process::Command::new(exe)
            .args(["--exact", "guard::tests::panic_hook_hands_back", "--nocapture", "--test-threads=1"])
            .env(FLAG, &marker)
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert_eq!(std::fs::read(&marker).unwrap(), b"yes");
    }
}
