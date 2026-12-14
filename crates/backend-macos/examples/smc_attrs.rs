//! `cargo run -p siliconfan-backend-macos --example smc_attrs`: every SMC key's attribute byte,
//! grouped, with the keys carrying 0x10 listed (macOS only; a measurement aid).
#[cfg(target_os = "macos")]
fn main() {
    use std::collections::BTreeMap;
    use siliconfan_backend_macos::os::SmcIo;
    let mut s = siliconfan_backend_macos::os_stub::RealSmc::open().expect("open AppleSMC");
    let n = s.key_count().unwrap();
    let mut by: BTreeMap<u8, Vec<String>> = BTreeMap::new();
    for i in 0..n {
        let Ok(k) = s.key_at(i) else { continue };
        let Ok(info) = s.key_info(k) else { continue };
        let ok = s.read_bytes(k, info.size).is_ok();
        by.entry(info.attr).or_default().push(format!("{}:{}{}", String::from_utf8_lossy(&k), String::from_utf8_lossy(&info.ty).trim(), if ok { "" } else { "!" }));
    }
    println!("#KEY {n}");
    for (a, ks) in &by {
        let show = if a & 0x10 != 0 { ks.join(" ") } else { ks.iter().take(6).cloned().collect::<Vec<_>>().join(" ") };
        println!("{a:#04x} ({}): {show}", ks.len());
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {}
