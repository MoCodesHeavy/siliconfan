//! `sudo fan_probe [RPM]`: what the SMC does, second by second, when SiliconFan takes the fan.
//! Writes only `F0Md` and `F0Tg`, and always sets `F0Md=0` (Apple) at the end, also on Ctrl-C.
//! A measurement aid for the Mac session (test item 4).
#[cfg(target_os = "macos")]
fn main() {
    use siliconfan_backend_macos::os::SmcIo;
    use siliconfan_backend_macos::os_stub::RealSmc;
    use std::time::{Duration, Instant};

    let rpm: f32 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(2500.0);
    let mut s = RealSmc::open().expect("open AppleSMC");
    let f = |s: &mut RealSmc, k: &[u8; 4]| s.read_bytes(*k, 4).ok().map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let u = |s: &mut RealSmc, k: &[u8; 4]| s.read_bytes(*k, 1).ok().map(|b| b[0]);
    let show = |s: &mut RealSmc, t0: Instant, note: &str| {
        println!(
            "{:5.2}s  Md={:?} St={:?} Tg={:?} Ac={:?}  {note}",
            t0.elapsed().as_secs_f32(),
            u(s, b"F0Md"),
            u(s, b"F0St"),
            f(s, b"F0Tg"),
            f(s, b"F0Ac")
        )
    };
    // Ctrl-C: hand back from a second connection, then exit.
    let _ = ctrlc_handback();

    let t0 = Instant::now();
    show(&mut s, t0, "before");
    let r = s.write_bytes(*b"F0Md", &[1]);
    show(&mut s, t0, &format!("F0Md=1 -> {r:?}"));
    let r = s.write_bytes(*b"F0Tg", &rpm.to_le_bytes());
    show(&mut s, t0, &format!("F0Tg={rpm} -> {r:?}"));
    // Watch 8 s; rewrite both each second, as a retrying controller would.
    let mut last = Instant::now();
    while t0.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(250));
        let mut note = String::new();
        if last.elapsed() >= Duration::from_secs(1) {
            let a = s.write_bytes(*b"F0Md", &[1]);
            let b = s.write_bytes(*b"F0Tg", &rpm.to_le_bytes());
            note = format!("rewrite Md {:?} Tg {:?}", a.is_ok(), b.is_ok());
            last = Instant::now();
        }
        show(&mut s, t0, &note);
    }
    // Watch 4 s more without rewriting: does it hold on its own?
    let t1 = Instant::now();
    while t1.elapsed() < Duration::from_secs(4) {
        std::thread::sleep(Duration::from_millis(500));
        show(&mut s, t0, "no rewrite");
    }
    let r = s.write_bytes(*b"F0Md", &[0]);
    show(&mut s, t0, &format!("F0Md=0 (Apple) -> {r:?}"));
}

#[cfg(target_os = "macos")]
fn ctrlc_handback() -> std::io::Result<()> {
    extern "C" fn on_int(_: i32) {
        use siliconfan_backend_macos::os::SmcIo;
        if let Ok(mut s) = siliconfan_backend_macos::os_stub::RealSmc::open() {
            let _ = s.write_bytes(*b"F0Md", &[0]);
        }
        std::process::exit(130);
    }
    extern "C" {
        fn signal(sig: i32, handler: extern "C" fn(i32)) -> usize;
    }
    unsafe {
        signal(2, on_int);
        signal(15, on_int);
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn main() {}
