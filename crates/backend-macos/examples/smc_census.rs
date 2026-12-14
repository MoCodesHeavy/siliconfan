//! `smc_census`: how `#KEY` breaks down into what SiliconFan shows (test item 2). Read-only.
#[cfg(target_os = "macos")]
fn main() {
    use siliconfan_backend_macos::os::SmcIo;
    use siliconfan_core::smc::sensor_kind;
    use std::collections::BTreeMap;
    const NUMERIC: [&str; 10] = ["flt", "ioft", "ui8", "ui16", "ui32", "ui64", "si8", "si16", "si32", "si64"];
    let table: Vec<&str> = siliconfan_core::hwmon_keys::ASAHI_KEYS.iter().map(|k| k.key).collect();
    let mut s = siliconfan_backend_macos::os_stub::RealSmc::open().expect("open AppleSMC");
    let n = s.key_count().unwrap();
    let mut c: BTreeMap<&str, usize> = BTreeMap::new();
    let mut types: BTreeMap<String, usize> = BTreeMap::new();
    for i in 0..n {
        let Ok(k) = s.key_at(i) else { *c.entry("no key at index").or_default() += 1; continue };
        let name = String::from_utf8_lossy(&k).into_owned();
        let Ok(info) = s.key_info(k) else { *c.entry("no key info").or_default() += 1; continue };
        let ty = String::from_utf8_lossy(&info.ty).trim().to_string();
        let what = if sensor_kind(&name).is_none() {
            "not T/P/I/V"
        } else if !NUMERIC.contains(&ty.as_str()) {
            *types.entry(ty).or_default() += 1;
            "T/P/I/V, non-numeric type"
        } else if table.contains(&name.as_str()) {
            "table key (hwmon id)"
        } else if s.read_bytes(k, info.size).is_err() {
            "T/P/I/V numeric, unreadable"
        } else {
            if std::env::var_os("SF_LIST").is_some() {
                eprintln!("{name} {ty} {:?}", s.read_bytes(k, info.size).ok().and_then(|b| siliconfan_core::smc::decode(&format!("{ty:<4}"), &b)));
            }
            "smc.<KEY> sensor"
        };
        *c.entry(what).or_default() += 1;
    }
    println!("#KEY {n}");
    for (k, v) in &c {
        println!("  {v:5}  {k}");
    }
    println!("  non-numeric T/P/I/V types: {types:?}");
}

#[cfg(not(target_os = "macos"))]
fn main() {}
