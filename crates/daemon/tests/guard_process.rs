//! The real `siliconfand --guard` process: handshake, refusal, and replacing a stuck guard.
use std::path::Path;
use std::time::{Duration, Instant};

use siliconfan_daemon::guard::{clear_old_guard, spawn_guard, GuardLock, OldGuard};

fn exe() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_siliconfand"))
}

#[test]
fn guard_confirms_it_holds_the_lock() {
    let d = tempfile::tempdir().unwrap();
    let lock = d.path().join("guard.lock");
    let (mut child, hb) = spawn_guard(exe(), &lock).expect("guard started");
    assert!(GuardLock::take(&lock).is_err(), "the guard holds the lock once spawn_guard returns");
    drop(hb); // daemon gone → guard hands back and exits
    let t = Instant::now();
    while child.try_wait().unwrap().is_none() {
        assert!(t.elapsed() < Duration::from_secs(3), "guard did not exit");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn spawn_fails_when_the_guard_cannot_take_the_lock() {
    let d = tempfile::tempdir().unwrap();
    let lock = d.path().join("guard.lock");
    let _held = GuardLock::take(&lock).unwrap();
    let t = Instant::now();
    assert!(spawn_guard(exe(), &lock).is_err(), "no confirmation → error (daemon stays monitor-only)");
    assert!(t.elapsed() < Duration::from_secs(5));
}

#[test]
fn stuck_guard_is_killed_and_fan_handed_back() {
    let d = tempfile::tempdir().unwrap();
    let lock = d.path().join("guard.lock");
    let (mut old, _hb) = spawn_guard(exe(), &lock).unwrap();
    let pid = old.id() as i32;
    nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), nix::sys::signal::Signal::SIGSTOP).unwrap();
    let mut handed = 0;
    let r = clear_old_guard(&lock, Duration::from_millis(300), || handed += 1).unwrap();
    assert_eq!(r, OldGuard::Killed(pid));
    assert_eq!(handed, 1);
    assert!(!old.wait().unwrap().success());
    assert!(GuardLock::take(&lock).is_ok());
}

#[test]
fn daemon_notices_a_dead_guard() {
    use siliconfan_daemon::guard::GuardHandle;
    let d = tempfile::tempdir().unwrap();
    let lock = d.path().join("guard.lock");
    let (child, hb) = spawn_guard(exe(), &lock).unwrap();
    let pid = child.id() as i32;
    let h = GuardHandle::new(child, hb);
    assert!(h.alive());
    nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), nix::sys::signal::Signal::SIGKILL).unwrap();
    let t = Instant::now();
    while h.alive() {
        assert!(t.elapsed() < Duration::from_secs(2), "dead guard not noticed");
        std::thread::sleep(Duration::from_millis(20));
    }
}
