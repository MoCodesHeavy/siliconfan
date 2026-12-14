//! `read_cost`: what one daemon tick's `Backend::read` costs, and its parts (test item 9).
//! It gives the backend the daemon's fresh set (`keep_fresh`): curve inputs (`SF_CURVES`,
//! comma-separated, default the Mac config's four), CPU/GPU die temperatures, metrics with a
//! role and "CPU power (…)" parts, as `server.rs` `fresh_ids` does. Then it times normal
//! ticks and every `SLOW_EVERY`th tick apart and counts the SMC keys each one reads.
#[cfg(target_os = "macos")]
fn main() {
    use siliconfan_backend_macos::os::{Host, SmcIo};
    use siliconfan_core::backend::Backend;
    use siliconfan_core::metric::Group;
    use siliconfan_core::smc_sensors::SLOW_EVERY;
    use std::collections::HashSet;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Instant;

    /// The real SMC, counting value reads.
    struct Counting(siliconfan_backend_macos::os_stub::RealSmc, Arc<AtomicUsize>);
    impl SmcIo for Counting {
        fn key_count(&mut self) -> std::io::Result<u32> { self.0.key_count() }
        fn key_at(&mut self, i: u32) -> std::io::Result<[u8; 4]> { self.0.key_at(i) }
        fn key_info(&mut self, k: [u8; 4]) -> std::io::Result<siliconfan_backend_macos::os::KeyInfo> { self.0.key_info(k) }
        fn read_bytes(&mut self, k: [u8; 4], n: u8) -> std::io::Result<Vec<u8>> {
            self.1.fetch_add(1, Ordering::Relaxed);
            self.0.read_bytes(k, n)
        }
        fn write_bytes(&mut self, k: [u8; 4], b: &[u8]) -> std::io::Result<()> { self.0.write_bytes(k, b) }
    }

    let reads = Arc::new(AtomicUsize::new(0));
    let smc = siliconfan_backend_macos::os_stub::RealSmc::open().ok().map(|s| Counting(s, reads.clone()));
    let mut b = siliconfan_backend_macos::MacBackend::new(siliconfan_backend_macos::os_stub::RealHost::new(), smc);
    let mut info = b.discover();
    siliconfan_core::roles::assign(&mut info);
    let curves = std::env::var("SF_CURVES").unwrap_or_else(|_| "temp.max,gpu.die.max,hwmon.macsmc_hwmon.heatpipe-power,cpu.load.total".into());
    let mut fresh: HashSet<String> = curves.split(',').map(String::from).collect();
    fresh.extend(info.iter().filter(|i| i.group == Group::Temperature && (i.label.starts_with("CPU ") || i.label.starts_with("GPU "))).map(|i| i.id.clone()));
    fresh.extend(info.iter().filter(|i| i.role.is_some()).map(|i| i.id.clone()));
    fresh.extend(info.iter().filter(|i| i.group == Group::Power && i.label.starts_with("CPU power (")).map(|i| i.id.clone()));
    b.keep_fresh(&fresh);
    let smc_ids = info.iter().filter(|i| i.id.starts_with("smc.")).count();
    let smc_fresh = info.iter().filter(|i| i.id.starts_with("smc.") && fresh.contains(&i.id)).count();
    println!("metrics {} (smc.* {smc_ids}, of them fresh {smc_fresh}); fresh set {} ids", info.len(), fresh.len());

    let cpu = || {
        let mut r: Rusage = unsafe { std::mem::zeroed() };
        unsafe { getrusage(0, &mut r) };
        (r.utime_s as f64 + r.utime_us as f64 / 1e6) + (r.stime_s as f64 + r.stime_us as f64 / 1e6)
    };
    // Line the tick counter up so tick 0 of each round is the full read.
    let warm = SLOW_EVERY as usize; // discover() above left the counter at 0
    for _ in 0..warm {
        b.read();
    }
    let rounds = 6;
    let (mut full, mut normal) = ((0.0, 0.0, 0usize, 0usize), (0.0, 0.0, 0usize, 0usize));
    let t_all = Instant::now();
    let c_all = cpu();
    for _ in 0..rounds {
        for k in 0..SLOW_EVERY {
            let (c0, t0, r0) = (cpu(), Instant::now(), reads.load(Ordering::Relaxed));
            b.read();
            let (dc, dt, dr) = (cpu() - c0, t0.elapsed().as_secs_f64(), reads.load(Ordering::Relaxed) - r0);
            let slot = if k == 0 { &mut full } else { &mut normal };
            slot.0 += dc;
            slot.1 += dt;
            slot.2 += dr;
            slot.3 += 1;
        }
    }
    let n = (rounds * SLOW_EVERY as usize) as f64;
    println!("Backend::read     {:6.2} ms CPU, {:6.2} ms wall per tick (mean of {n} ticks)", (cpu() - c_all) * 1e3 / n, t_all.elapsed().as_secs_f64() * 1e3 / n);
    for (name, s) in [("normal tick", normal), (&*format!("every {SLOW_EVERY}th tick"), full)] {
        let k = s.3 as f64;
        println!("  {name:18} {:6.2} ms CPU, {:6.2} ms wall, {:5.1} SMC key reads ({} ticks)", s.0 * 1e3 / k, s.1 * 1e3 / k, s.2 as f64 / k, s.3);
    }
    let n = 20;
    let mut h = siliconfan_backend_macos::os_stub::RealHost::new();
    let _ = h.clocks();
    let parts: Vec<(&str, Box<dyn Fn(&mut siliconfan_backend_macos::os_stub::RealHost)>)> = vec![
        ("clocks (IOReport)", Box::new(|h| drop(h.clocks()))),
        ("cpu_ticks", Box::new(|h| drop(h.cpu_ticks()))),
        ("vm_pages", Box::new(|h| drop(h.vm_pages()))),
        ("swap_used", Box::new(|h| drop(h.swap_used()))),
        ("battery (IORegistry)", Box::new(|h| drop(h.battery()))),
    ];
    for (name, f) in parts {
        let c0 = cpu();
        for _ in 0..n {
            f(&mut h);
        }
        println!("  {name:20} {:6.2} ms CPU", (cpu() - c0) * 1e3 / n as f64);
    }
}

#[cfg(target_os = "macos")]
#[repr(C)]
struct Rusage {
    utime_s: i64,
    utime_us: i32,
    stime_s: i64,
    stime_us: i32,
    rest: [i64; 14],
}
#[cfg(target_os = "macos")]
extern "C" {
    fn getrusage(who: i32, r: *mut Rusage) -> i32;
}

#[cfg(not(target_os = "macos"))]
fn main() {}
