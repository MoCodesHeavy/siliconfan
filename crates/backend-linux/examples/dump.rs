//! Prints every metric this machine exposes, twice one second apart (so CPU load shows).
use siliconfan_backend_linux::LinuxBackend;
use siliconfan_core::backend::Backend;

fn main() {
    let mut b = LinuxBackend::new("/sys".into(), "/proc".into());
    let info = b.discover();
    b.read();
    std::thread::sleep(std::time::Duration::from_secs(1));
    let samples = b.read();
    for i in &info {
        let v = samples.iter().find(|s| s.id == i.id).map(|s| format!("{:.3}", s.value)).unwrap_or("-".into());
        println!("{:<12} {:<48} {:>14} {:?}   {}", format!("{:?}", i.group), i.id, v, i.unit, i.label);
    }
}
