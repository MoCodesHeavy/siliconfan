//! `sudo handback_probe`: is an `F0Md=0` written while the fan is still spinning up (`F0St`=1)
//! kept or lost? For each delay, takes the fan (`F0Md=1`, `F0Tg`=3000), writes `F0Md=0` after
//! that delay, and watches `F0Md`/`F0St` for 6 s. Writes only `F0Md` and `F0Tg`; ends with
//! `F0Md=0` re-written until it reads back. Stop the SiliconFan service first.
#[cfg(target_os = "macos")]
fn main() {
    use siliconfan_backend_macos::os::SmcIo;
    use siliconfan_backend_macos::os_stub::RealSmc;
    use std::time::{Duration, Instant};

    let mut s = RealSmc::open().expect("open AppleSMC");
    let u = |s: &mut RealSmc, k: &[u8; 4]| s.read_bytes(*k, 1).ok().map(|b| b[0]);
    let f = |s: &mut RealSmc, k: &[u8; 4]| s.read_bytes(*k, 4).ok().map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as i32);
    let settle_apple = |s: &mut RealSmc| {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(15) {
            let _ = s.write_bytes(*b"F0Md", &[0]);
            std::thread::sleep(Duration::from_millis(500));
            if u(s, b"F0Md") == Some(0) && u(s, b"F0St") == Some(3) {
                return true;
            }
        }
        false
    };
    for delay_ms in [100u64, 300, 1000, 2000, 4000] {
        assert!(settle_apple(&mut s), "fan would not go back to Apple");
        std::thread::sleep(Duration::from_secs(3));
        let t0 = Instant::now();
        s.write_bytes(*b"F0Md", &[1]).unwrap();
        s.write_bytes(*b"F0Tg", &3000f32.to_le_bytes()).unwrap();
        std::thread::sleep(Duration::from_millis(delay_ms));
        let st_at = u(&mut s, b"F0St");
        let r = s.write_bytes(*b"F0Md", &[0]);
        println!("delay {delay_ms} ms: F0St at hand-back {st_at:?}, F0Md=0 -> {r:?}");
        let mut line = String::new();
        while t0.elapsed() < Duration::from_millis(delay_ms) + Duration::from_secs(6) {
            std::thread::sleep(Duration::from_millis(500));
            line += &format!(" [{:.1}s Md={:?} St={:?} Ac={:?}]", t0.elapsed().as_secs_f32(), u(&mut s, b"F0Md"), u(&mut s, b"F0St"), f(&mut s, b"F0Ac"));
        }
        let kept = u(&mut s, b"F0Md") == Some(0);
        println!("  {}{line}", if kept { "KEPT" } else { "LOST" });
    }
    println!("end: back to Apple {}", settle_apple(&mut s));
}

#[cfg(not(target_os = "macos"))]
fn main() {}
