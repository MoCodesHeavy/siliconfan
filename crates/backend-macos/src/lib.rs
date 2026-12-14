//! SiliconFan's macOS backend. Everything here except `os_stub.rs` is plain Rust, tested on any
//! OS; the IOKit / IOReport / Mach calls sit behind the traits in `os.rs`.
pub mod board;
pub mod cpu;
pub mod dvfs;
pub mod fan;
pub mod mem;
pub mod os;
pub mod smc;
#[cfg(test)]
mod fake;
#[cfg(target_os = "macos")]
pub mod os_stub;


use std::collections::HashSet;

use siliconfan_core::backend::Backend;
use siliconfan_core::chips::{board_facts, chip_facts};
use siliconfan_core::hwmon_keys::{fan_keys, fan_label, hwmon_id, ASAHI_KEYS};
use siliconfan_core::metric::{Group, MetricInfo, Sample, Unit};
use siliconfan_core::smc::decode;
use siliconfan_core::smc_sensors::{SmcPort, SmcSensors};
use siliconfan_core::sysinfo::{AneInfo, Board, Chip, ClusterInfo, CoreType, GpuInfo, MemoryInfo, SmcStatus, SystemInfo};

use crate::cpu::{cluster_label, cluster_policies, Cluster};
use crate::os::{CpuTicks, Host, SmcIo};
use crate::smc::IokitSmcPort;

/// An SMC key reported under its Fedora hwmon ID.
struct HwKey {
    key: String,
    ty: String,
    id: String,
}

struct Smc<I: SmcIo> {
    port: IokitSmcPort<I>,
    sensors: SmcSensors,
    hw: Vec<HwKey>,
}

pub struct MacBackend<H: Host, I: SmcIo> {
    host: H,
    smc_io: Option<I>,
    smc: Option<Smc<I>>,
    smc_status: SmcStatus,
    clusters: Vec<Cluster>,
    prev_ticks: Option<Vec<CpuTicks>>,
    info: SystemInfo,
    /// From [`Backend::keep_fresh`], applied to the SMC sensors whenever they are (re)built;
    /// `None` until the daemon sends one (the sensors then read every temperature each tick).
    fresh: Option<HashSet<String>>,
}

fn mk(id: impl Into<String>, label: impl Into<String>, group: Group, unit: Unit, role: Option<String>) -> MetricInfo {
    let mut m = MetricInfo::new(id.into(), label.into(), group, unit);
    m.role = role;
    m
}

fn cpu_range(cpus: &[usize]) -> String {
    match (cpus.first(), cpus.last()) {
        (Some(a), Some(b)) if a != b => format!("{a}-{b}"),
        (Some(a), _) => a.to_string(),
        _ => String::new(),
    }
}

impl<H: Host, I: SmcIo> MacBackend<H, I> {
    /// `smc`: an open AppleSMC connection, or `None` if it couldn't be opened.
    pub fn new(host: H, smc: Option<I>) -> MacBackend<H, I> {
        let smc_status = if smc.is_some() { SmcStatus::default() } else { SmcStatus::Error { message: "AppleSMC could not be opened".into() } };
        MacBackend { host, smc_io: smc, smc: None, smc_status, clusters: Vec::new(), prev_ticks: None, info: SystemInfo::default(), fresh: None }
    }

    fn discover_smc(&mut self, soc: Option<&str>) -> Vec<MetricInfo> {
        if self.smc.is_none() {
            if let Some(io) = self.smc_io.take() {
                let mut port = IokitSmcPort::new(io);
                match port.list() {
                    Ok(listed) => {
                        // Named keys are looked up directly: on Apple silicon the writable fan
                        // keys carry the 0x10 "function" bit (F0Tg 0xd4, F0Md 0xd0), so the
                        // generic list (same filter as Fedora's module) leaves them out.
                        let ty_of = |io: &mut I, k: &str| -> Option<String> {
                            if let Some(l) = listed.iter().find(|l| l.key == k) {
                                return Some(l.ty.clone());
                            }
                            let info = io.key_info(crate::os::fourcc(k)?).ok().filter(|i| i.attr & crate::os::ATTR_READ != 0)?;
                            Some(format!("{:<4}", String::from_utf8_lossy(&info.ty).trim_end_matches('\0')))
                        };
                        let mut hw = Vec::new();
                        let mut skip: HashSet<String> = HashSet::new();
                        for r in ASAHI_KEYS.iter() {
                            if let Some(ty) = ty_of(&mut port.io, r.key) {
                                hw.push(HwKey { key: r.key.into(), ty, id: hwmon_id(r.label) });
                                skip.insert(r.key.into());
                            }
                        }
                        let fans = crate::fan::fan_count(&mut port.io);
                        for i in 0..fans {
                            let keys = fan_keys(i);
                            let base = hwmon_id(&fan_label(i));
                            for (k, suffix) in keys.iter().zip(["", "-target", "-min", "-max"]) {
                                if let Some(ty) = ty_of(&mut port.io, k) {
                                    hw.push(HwKey { key: k.clone(), ty, id: format!("{base}{suffix}") });
                                }
                            }
                            skip.extend(keys);
                        }
                        match SmcSensors::discover(&mut port, soc, &skip) {
                            Ok(mut sensors) => {
                                if let Some(ids) = &self.fresh {
                                    sensors.set_fresh(ids);
                                }
                                self.smc_status = SmcStatus::Active { keys: sensors.count() + hw.len() };
                                self.smc = Some(Smc { port, sensors, hw });
                            }
                            Err(e) => {
                                self.smc_status = SmcStatus::Error { message: e.to_string() };
                                self.smc_io = Some(port.io); // tried again at the next rediscovery
                            }
                        }
                    }
                    Err(e) => {
                        self.smc_status = SmcStatus::Error { message: e.to_string() };
                        self.smc_io = Some(port.io); // tried again at the next rediscovery
                    }
                }
            }
        }
        let Some(smc) = &self.smc else { return Vec::new() };
        let mut out: Vec<MetricInfo> = Vec::new();
        for h in &smc.hw {
            let (label, group, unit) = ASAHI_KEYS
                .iter()
                .find(|r| r.key == h.key)
                .map(|r| (r.label.to_string(), r.group, r.unit))
                .unwrap_or_else(|| (fan_metric_label(&h.id), Group::Fan, Unit::Rpm));
            out.push(MetricInfo::new(h.id.clone(), label, group, unit));
        }
        out.extend(smc.sensors.infos());
        out
    }

    fn cpu_infos(&self) -> Vec<MetricInfo> {
        let mut v = Vec::new();
        for c in &self.clusters {
            let n = c.policy.trim_start_matches("policy");
            let kind = if c.core_type == CoreType::Efficiency { "e" } else { "p" };
            let base = format!("CPU cluster {n} clock (cpus {})", cpu_range(&c.cpus));
            let clock = c.name.as_deref().map(|name| cluster_label(name, c.cpus.len())).unwrap_or_else(|| base.clone());
            let load = c.name.as_deref().map(|name| format!("{name} ×{} load", c.cpus.len())).unwrap_or_else(|| format!("CPU cluster {n} load"));
            v.push(mk(format!("cpu.freq.{}", c.policy), clock, Group::Clock, Unit::MHz, Some(format!("clock.cluster.{kind}"))));
            v.push(mk(format!("cpu.freq.{}-max", c.policy), format!("{base} max"), Group::Clock, Unit::MHz, None));
            v.push(mk(format!("cpu.load.{}", c.policy), load, Group::Load, Unit::Percent, Some(format!("load.cluster.{kind}"))));
        }
        v.push(mk("cpu.load.total", "CPU load (all)", Group::Load, Unit::Percent, None));
        for c in self.clusters.iter().flat_map(|c| c.cpus.iter()) {
            v.push(mk(format!("cpu.load.core{c}"), format!("CPU {c} load"), Group::Load, Unit::Percent, Some(format!("load.core.{c}"))));
        }
        v
    }
}

/// `hwmon.macsmc_hwmon.fan-target` → "Fan target", `…fan-2-min` → "Fan 2 min".
fn fan_metric_label(id: &str) -> String {
    let tail = id.trim_start_matches("hwmon.macsmc_hwmon.");
    let mut words: Vec<String> = tail.split('-').map(String::from).collect();
    if let Some(w) = words.first_mut() {
        *w = "Fan".into();
    }
    words.join(" ")
}

impl<H: Host, I: SmcIo> Backend for MacBackend<H, I> {
    fn keep_fresh(&mut self, ids: &HashSet<String>) {
        self.fresh = Some(ids.clone());
        if let Some(smc) = &mut self.smc {
            smc.sensors.set_fresh(ids);
        }
    }

    fn discover(&mut self) -> Vec<MetricInfo> {
        let (board, soc) = self.host.compatible().map(|c| board::board_and_soc(&c)).unwrap_or((None, None));
        self.clusters = cluster_policies(&self.host.perf_levels().unwrap_or_default(), soc.as_deref());
        let mut info = self.cpu_infos();
        for (id, label) in [("mem.total", "Memory total"), ("mem.available", "Memory available"), ("mem.used", "Memory used"), ("swap.used", "Swap used")] {
            info.push(mk(id, label, Group::Memory, Unit::Bytes, None));
        }
        info.push(mk("mem.bandwidth", "Memory bandwidth (DRAM)", Group::Memory, Unit::BytesPerSecond, Some("mem.bandwidth".into())));
        if matches!(self.host.battery(), Ok(Some(_))) {
            info.push(mk("battery.voltage", "Battery voltage", Group::Voltage, Unit::Volt, None));
            info.push(mk("battery.current", "Battery current", Group::Current, Unit::Ampere, None));
            info.push(mk("battery.power", "Battery power", Group::Power, Unit::Watt, None));
            info.push(mk("battery.temp", "Battery temperature", Group::Temperature, Unit::Celsius, None));
        }
        info.push(mk("gpu.load", "GPU usage", Group::Load, Unit::Percent, Some("load.gpu".into())));
        info.push(mk("gpu.freq", "GPU clock", Group::Clock, Unit::MHz, Some("clock.gpu".into())));
        info.extend(self.discover_smc(soc.as_deref()));

        let facts = soc.as_deref().and_then(chip_facts);
        if facts.is_some_and(|f| f.ane_cores.is_some()) {
            info.push(mk("ane.traffic", "Neural Engine memory traffic", Group::Load, Unit::BytesPerSecond, Some("ane.traffic".into())));
        }
        let bfacts = board.as_deref().and_then(board_facts);
        let clocks = self.host.clocks().unwrap_or_default();
        let max_of = |t: CoreType| clocks.cluster_max_mhz.iter().find(|(c, _)| *c == t).map(|(_, m)| *m).unwrap_or(0.0);
        self.info = SystemInfo {
            chip: facts.map(|f| Chip { name: f.name.into(), codename: f.codename.map(Into::into), process: f.process.map(Into::into), transistors_b: f.transistors_b }),
            board_facts: bfacts.map(|b| Board { model: b.model.into() }),
            clusters: self.clusters.iter().map(|c| ClusterInfo { name: c.name.clone(), core_type: c.core_type, cpus: c.cpus.clone(), max_mhz: max_of(c.core_type), governor: None }).collect(),
            gpu: Some(GpuInfo { generation: None, cores: bfacts.and_then(|b| b.gpu_cores), max_mhz: None }),
            ane: facts.and_then(|f| Some(AneInfo { cores: f.ane_cores?, tops: f.ane_tops? })),
            memory: MemoryInfo {
                total_bytes: self.host.vm_pages().ok().map(|p| p.total_bytes),
                kind: facts.and_then(|f| f.mem_kind).map(Into::into),
                bus_bits: facts.and_then(|f| f.mem_bus_bits),
                peak_gbs: facts.and_then(|f| f.mem_peak_gbs),
            },
            soc,
            board,
            smc: self.smc_status.clone(),
        };
        info
    }

    fn read(&mut self) -> Vec<Sample> {
        let mut out = Vec::new();
        let mut push = |id: &str, v: Option<f64>| {
            if let Some(value) = v.filter(|v| v.is_finite()) {
                out.push(Sample { id: id.into(), value });
            }
        };
        if let Ok(c) = self.host.clocks() {
            for cl in &self.clusters {
                let find = |list: &[(CoreType, f64)]| list.iter().find(|(t, _)| *t == cl.core_type).map(|(_, m)| *m);
                push(&format!("cpu.freq.{}", cl.policy), find(&c.cluster_mhz));
                push(&format!("cpu.freq.{}-max", cl.policy), find(&c.cluster_max_mhz));
            }
            push("gpu.freq", c.gpu_mhz);
            push("gpu.load", c.gpu_busy);
            push("ane.traffic", c.ane_bytes_per_s);
            push("mem.bandwidth", c.dram_bytes_per_s);
        }
        if let Ok(now) = self.host.cpu_ticks() {
            if let Some(prev) = &self.prev_ticks {
                let l = cpu::loads(prev, &now, &self.clusters);
                push("cpu.load.total", l.total);
                for (p, v) in &l.clusters {
                    push(&format!("cpu.load.{p}"), Some(*v));
                }
                for (i, v) in l.cores.iter().enumerate() {
                    push(&format!("cpu.load.core{i}"), Some(*v));
                }
            }
            self.prev_ticks = Some(now);
        }
        if let Ok(p) = self.host.vm_pages() {
            push("mem.total", Some(p.total_bytes as f64));
            push("mem.available", Some(mem::available_bytes(&p) as f64));
            push("mem.used", Some(mem::used_bytes(&p) as f64));
        }
        push("swap.used", self.host.swap_used().ok().map(|v| v as f64));
        if let Ok(Some(b)) = self.host.battery() {
            push("battery.voltage", Some(b.voltage));
            push("battery.current", Some(b.current));
            push("battery.power", Some(b.power));
            push("battery.temp", Some(b.temp));
        }
        if let Some(smc) = &mut self.smc {
            for h in &smc.hw {
                let v = smc.port.read_key(&h.key).ok().and_then(|b| decode(&h.ty, &b));
                push(&h.id, v);
            }
            // On error the keys are left out, so curves on them count as lost.
            if let Ok(v) = smc.sensors.read(&mut smc.port) {
                out.extend(v);
            }
        }
        #[cfg(debug_assertions)]
        {
            static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
            let t0 = *T0.get_or_init(std::time::Instant::now);
            test_drop(&mut out, std::env::var("SILICONFAN_TEST_DROP").ok().as_deref(), t0.elapsed());
        }
        out
    }

    fn system_info(&self) -> SystemInfo {
        self.info.clone()
    }
}

/// Debug builds only, for the lost-sensor check on real hardware (HANDOFF test 5):
/// `SILICONFAN_TEST_DROP=<id>:<secs>` leaves sample `<id>` out once `<secs>` have passed since
/// the first read, so a curve on it goes from seen to lost.
#[cfg(debug_assertions)]
fn test_drop(out: &mut Vec<Sample>, spec: Option<&str>, elapsed: std::time::Duration) {
    let Some((id, secs)) = spec.and_then(|s| s.rsplit_once(':')) else { return };
    if secs.parse::<f64>().is_ok_and(|s| elapsed.as_secs_f64() >= s) {
        out.retain(|x| x.id != id);
    }
}

/// The real backend on this Mac.
#[cfg(target_os = "macos")]
pub fn new_system() -> MacBackend<os_stub::RealHost, os_stub::RealSmc> {
    MacBackend::new(os_stub::RealHost::new(), os_stub::RealSmc::open().ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{FakeHost, FakeIo};
    use siliconfan_core::sysinfo::SmcStatus;

    fn backend() -> MacBackend<FakeHost, FakeIo> {
        MacBackend::new(FakeHost::j493(), Some(FakeIo::j493()))
    }

    #[test]
    fn smc_listing_that_fails_once_is_tried_again() {
        let io = FakeIo::j493();
        *io.fail_listing.lock().unwrap() = 1;
        let mut b = MacBackend::new(FakeHost::j493(), Some(io));
        assert!(!b.discover().iter().any(|i| i.id.starts_with("smc.")), "first listing failed");
        assert!(matches!(b.system_info().smc, SmcStatus::Error { .. }));
        assert!(b.discover().iter().any(|i| i.id.starts_with("smc.")), "the next rediscovery lists them");
        assert!(matches!(b.system_info().smc, SmcStatus::Active { .. }));
    }

    #[test]
    fn test_drop_removes_the_sample_only_after_its_time() {
        use std::time::Duration;
        let all = || vec![Sample { id: "smc.TB0T".into(), value: 31.0 }, Sample { id: "temp.max".into(), value: 50.0 }];
        let mut v = all();
        test_drop(&mut v, Some("smc.TB0T:20"), Duration::from_secs(19));
        assert_eq!(v.len(), 2);
        test_drop(&mut v, Some("smc.TB0T:20"), Duration::from_secs(20));
        assert_eq!(v.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["temp.max"]);
        let mut v = all();
        test_drop(&mut v, None, Duration::from_secs(99));
        test_drop(&mut v, Some("nonsense"), Duration::from_secs(99));
        assert_eq!(v.len(), 2);
    }

    #[test]
    fn table_keys_get_hwmon_ids() {
        let mut b = backend();
        let ids: Vec<String> = b.discover().into_iter().map(|m| m.id).collect();
        assert!(ids.contains(&"hwmon.macsmc_hwmon.heatpipe-power".to_string()));
        assert!(ids.contains(&"smc.Tp01".to_string()));
        assert!(!ids.contains(&"smc.PHPC".to_string()));
    }

    #[test]
    fn fan_ids_match_fedora() {
        let mut b = backend();
        let info = b.discover();
        for (id, label) in [
            ("hwmon.macsmc_hwmon.fan", "Fan"),
            ("hwmon.macsmc_hwmon.fan-target", "Fan target"),
            ("hwmon.macsmc_hwmon.fan-min", "Fan min"),
            ("hwmon.macsmc_hwmon.fan-max", "Fan max"),
        ] {
            assert_eq!(info.iter().find(|m| m.id == id).map(|m| m.label.as_str()), Some(label), "{id}");
        }
        let v = b.read();
        assert_eq!(v.iter().find(|s| s.id == "hwmon.macsmc_hwmon.fan").map(|s| s.value), Some(2500.0));
        assert_eq!(v.iter().find(|s| s.id == "hwmon.macsmc_hwmon.heatpipe-power").map(|s| s.value), Some(3.5));
    }

    #[test]
    fn writable_fan_keys_with_attr_0x10_are_still_reported() {
        // F0Tg/F0Md carry 0x10 ("function") on the real j493; the generic list skips them, as
        // Fedora's module does, but the fan IDs must still appear.
        let mut b: MacBackend<FakeHost, FakeIo> = MacBackend::new(FakeHost::j493(), Some(FakeIo::j493_real()));
        let info = b.discover();
        let ids: Vec<&str> = info.iter().map(|m| m.id.as_str()).collect();
        for id in ["hwmon.macsmc_hwmon.fan", "hwmon.macsmc_hwmon.fan-target", "hwmon.macsmc_hwmon.fan-min", "hwmon.macsmc_hwmon.fan-max", "hwmon.macsmc_hwmon.heatpipe-power"] {
            assert!(ids.contains(&id), "{id} missing from {ids:?}");
        }
        assert!(!ids.iter().any(|i| i.starts_with("smc.F0")), "{ids:?}");
        let v = b.read();
        assert_eq!(v.iter().find(|s| s.id == "hwmon.macsmc_hwmon.fan-target").map(|s| s.value), Some(2500.0));
    }

    #[test]
    fn every_fedora_id_is_reported() {
        let mut b = backend();
        let info = b.discover();
        let _ = b.read();
        let v = b.read();
        for id in [
            "cpu.freq.policy0", "cpu.freq.policy0-max", "cpu.freq.policy4", "cpu.load.total", "cpu.load.policy0",
            "cpu.load.policy4", "cpu.load.core0", "cpu.load.core7", "mem.total", "mem.available", "mem.used",
            "swap.used", "battery.voltage", "battery.current", "battery.power", "battery.temp", "gpu.load", "gpu.freq", "ane.traffic", "mem.bandwidth",
        ] {
            assert!(info.iter().any(|m| m.id == id), "info {id}");
            assert!(v.iter().any(|s| s.id == id), "sample {id}");
        }
        let role = |id: &str| info.iter().find(|m| m.id == id).and_then(|m| m.role.clone());
        assert_eq!(role("cpu.freq.policy0").as_deref(), Some("clock.cluster.e"));
        assert_eq!(role("cpu.freq.policy4").as_deref(), Some("clock.cluster.p"));
        assert_eq!(role("cpu.load.policy4").as_deref(), Some("load.cluster.p"));
        assert_eq!(role("cpu.load.core3").as_deref(), Some("load.core.3"));
        assert_eq!(role("gpu.load").as_deref(), Some("load.gpu"));
        assert_eq!(role("gpu.freq").as_deref(), Some("clock.gpu"));
        assert_eq!(role("ane.traffic").as_deref(), Some("ane.traffic"));
        assert_eq!(role("mem.bandwidth").as_deref(), Some("mem.bandwidth"));
        assert_eq!(info.iter().find(|m| m.id == "cpu.freq.policy4").unwrap().label, "Avalanche ×4 clock");
    }

    #[test]
    fn system_info_from_iokit() {
        let mut b = backend();
        b.discover();
        let s = b.system_info();
        assert_eq!(s.soc.as_deref(), Some("t8112"));
        assert_eq!(s.board.as_deref(), Some("j493"));
        assert_eq!(s.chip.map(|c| c.name), Some("Apple M2".to_string()));
        assert_eq!(s.clusters.len(), 2);
        assert!(matches!(s.smc, SmcStatus::Active { .. }));
    }

    #[test]
    fn no_smc_still_reports_cpu() {
        let mut b: MacBackend<FakeHost, FakeIo> = MacBackend::new(FakeHost::j493(), None);
        let info = b.discover();
        assert!(info.iter().any(|m| m.id == "cpu.load.total"));
        assert!(!info.iter().any(|m| m.id.starts_with("smc.") || m.id.starts_with("hwmon.")));
        assert!(!matches!(b.system_info().smc, SmcStatus::Active { .. }));
    }
}
