use std::fs;
use std::path::Path;

use siliconfan_backend_linux::LinuxBackend;
use siliconfan_core::backend::Backend;

fn w(p: &Path, s: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, s).unwrap();
}

#[test]
fn backend_over_fixture_tree() {
    let t = tempfile::tempdir().unwrap();
    let sys = t.path().join("sys");
    let proc_ = t.path().join("proc");
    let h = sys.join("class/hwmon/hwmon3");
    w(&h.join("name"), "macsmc_hwmon\n");
    w(&h.join("temp1_input"), "47373\n");
    w(&h.join("temp1_label"), "NAND Flash Temperature\n");
    w(&h.join("fan1_input"), "1198\n");
    w(&h.join("fan1_label"), "Fan\n");
    let p0 = sys.join("devices/system/cpu/cpufreq/policy0");
    w(&p0.join("related_cpus"), "0\n");
    w(&p0.join("scaling_cur_freq"), "2424000\n");
    w(&sys.join("class/power_supply/macsmc-battery/uevent"), "POWER_SUPPLY_POWER_NOW=31554000\n");
    w(&proc_.join("stat"), "cpu  1 0 1 8 0 0 0 0\ncpu0 1 0 1 8 0 0 0 0\n");
    w(&proc_.join("meminfo"), "MemTotal: 100 kB\nMemAvailable: 40 kB\nSwapTotal: 0 kB\nSwapFree: 0 kB\n");

    let mut b = LinuxBackend::new(sys, proc_.clone());
    let ids: Vec<String> = b.discover().into_iter().map(|i| i.id).collect();
    for want in [
        "hwmon.macsmc_hwmon.nand-flash-temperature",
        "hwmon.macsmc_hwmon.fan",
        "cpu.freq.policy0",
        "battery.power",
        "mem.used",
        "cpu.load.policy0",
    ] {
        assert!(ids.iter().any(|i| i == want), "discover missing {want}: {ids:?}");
    }

    let first: Vec<String> = b.read().into_iter().map(|s| s.id).collect();
    for id in ids.iter().filter(|i| !i.starts_with("cpu.load.")) {
        assert!(first.contains(id), "read missing {id}");
    }
    assert!(!first.iter().any(|i| i.starts_with("cpu.load.")));

    w(&proc_.join("stat"), "cpu  6 0 1 13 0 0 0 0\ncpu0 6 0 1 13 0 0 0 0\n");
    let second = b.read();
    let load = second.iter().find(|s| s.id == "cpu.load.policy0").unwrap();
    assert_eq!(load.value, 50.0);
}

#[test]
fn rediscover_keeps_cpu_load() {
    let t = tempfile::tempdir().unwrap();
    let sys = t.path().join("sys");
    let proc_ = t.path().join("proc");
    w(&sys.join("devices/system/cpu/cpufreq/policy0/related_cpus"), "0\n");
    w(&proc_.join("stat"), "cpu  1 0 1 8 0 0 0 0\ncpu0 1 0 1 8 0 0 0 0\n");
    let mut b = LinuxBackend::new(sys, proc_.clone());
    b.discover();
    b.read();
    b.discover(); // periodic rescan
    w(&proc_.join("stat"), "cpu  6 0 1 13 0 0 0 0\ncpu0 6 0 1 13 0 0 0 0\n");
    assert!(b.read().iter().any(|s| s.id == "cpu.load.policy0"), "load sample lost after rediscover");
}
