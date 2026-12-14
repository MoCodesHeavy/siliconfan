//! The real `siliconfand` stops on SIGTERM even when it was started with the stop signals
//! blocked and ignored, as a root shell from macOS's admin dialog (authtrampoline) has them.
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use nix::sys::signal::{kill, sigaction, sigprocmask, SaFlags, SigAction, SigHandler, SigSet, SigmaskHow, Signal};
use nix::unistd::Pid;

#[test]
fn stops_on_sigterm_when_started_with_it_blocked_and_ignored() {
    let d = tempfile::tempdir().unwrap();
    let socket = d.path().join("s.sock");
    let config = d.path().join("c.toml");
    std::fs::write(&config, "mode = \"auto\"\n").unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_siliconfand"));
    cmd.arg("--socket").arg(&socket).arg("--config").arg(&config).stdout(Stdio::null()).stderr(Stdio::null());
    unsafe {
        cmd.pre_exec(|| {
            let mut s = SigSet::empty();
            for sig in [Signal::SIGTERM, Signal::SIGHUP, Signal::SIGINT] {
                s.add(sig);
                sigaction(sig, &SigAction::new(SigHandler::SigIgn, SaFlags::empty(), SigSet::empty()))?;
            }
            sigprocmask(SigmaskHow::SIG_BLOCK, Some(&s), None)?;
            Ok(())
        });
    }
    let mut child = cmd.spawn().unwrap();
    let t = Instant::now();
    while !socket.exists() {
        assert!(t.elapsed() < Duration::from_secs(10), "daemon did not start");
        std::thread::sleep(Duration::from_millis(20));
    }
    kill(Pid::from_raw(child.id() as i32), Signal::SIGTERM).unwrap();
    let t = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        if t.elapsed() > Duration::from_secs(3) {
            let _ = child.kill();
            panic!("still running 3 s after SIGTERM");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(status.success(), "{status:?}");
}
