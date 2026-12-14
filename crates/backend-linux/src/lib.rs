pub mod battery;
pub mod cpufreq;
pub mod hwmon;
pub mod meminfo;
pub mod procstat;
pub mod topology;
pub mod sysinfo;
pub mod smc;
pub mod ane;
pub mod gpu;

use std::fs;
use std::path::PathBuf;

use siliconfan_core::backend::Backend;
use siliconfan_core::metric::{MetricInfo, Sample};

/// Reads Linux sysfs/procfs. Production roots are `/sys` and `/proc`.
pub struct LinuxBackend {
    sys: PathBuf,
    proc_: PathBuf,
    dt: PathBuf,
    sensors: Vec<hwmon::HwSensor>,
    policies: Vec<(String, Vec<usize>)>,
    clusters: Vec<topology::Cluster>,
    load: procstat::CpuLoad,
    smc_open: SmcOpener,
    smc: Option<(Box<dyn smc::SmcPort>, smc::SmcSensors)>,
    smc_status: siliconfan_core::sysinfo::SmcStatus,
    ane: Option<(PathBuf, ane::AneLoad)>,
    gpu: Option<gpu::GpuTrace>,
    /// From [`Backend::keep_fresh`], applied to the SMC sensors whenever they are (re)built;
    /// `None` until the daemon sends one (the sensors then read every temperature each tick).
    fresh: Option<std::collections::HashSet<String>>,
}

/// Opens the SMC module's device; `None` when it isn't loaded.
pub type SmcOpener = Box<dyn FnMut() -> Option<Box<dyn smc::SmcPort>> + Send>;

impl LinuxBackend {
    pub fn new(sys: PathBuf, proc_: PathBuf) -> LinuxBackend {
        let dev = PathBuf::from(smc::DEV_PATH);
        LinuxBackend::with_smc(sys, proc_, Box::new(move || smc::open_dev(&dev).map(|d| Box::new(d) as Box<dyn smc::SmcPort>)))
    }

    pub fn with_smc(sys: PathBuf, proc_: PathBuf, smc_open: SmcOpener) -> LinuxBackend {
        LinuxBackend { dt: proc_.join("device-tree"), sys, proc_, sensors: Vec::new(), policies: Vec::new(), clusters: Vec::new(), load: procstat::CpuLoad::new(Vec::new()), smc_open, smc: None, smc_status: Default::default(), ane: None, gpu: None, fresh: None }
    }

    /// (Re)opens the SMC module if needed; never fails discovery.
    fn discover_smc(&mut self) -> Vec<MetricInfo> {
        use siliconfan_core::sysinfo::SmcStatus;
        if self.smc.is_none() {
            match (self.smc_open)() {
                None => self.smc_status = SmcStatus::NotLoaded,
                Some(mut port) => {
                    let soc = sysinfo::read_system_info(&self.dt, &self.sys_cpu(), "").soc;
                    let skip = smc::dt_hwmon_keys(&self.dt);
                    match smc::SmcSensors::discover(port.as_mut(), soc.as_deref(), &skip) {
                        Ok(mut s) => {
                            if let Some(ids) = &self.fresh {
                                s.set_fresh(ids);
                            }
                            self.smc_status = SmcStatus::Active { keys: s.count() };
                            self.smc = Some((port, s));
                        }
                        Err(e) => self.smc_status = SmcStatus::Error { message: e.to_string() },
                    }
                }
            }
        }
        self.smc.as_ref().map(|(_, s)| s.infos()).unwrap_or_default()
    }

    fn sys_cpu(&self) -> PathBuf {
        self.sys.join("devices/system/cpu")
    }

    fn power_supply(&self) -> PathBuf {
        self.sys.join("class/power_supply")
    }
}

/// Roles for cluster clocks/loads and per-core loads; Apple core names in cluster labels.
fn label_cpu_metrics(info: &mut [MetricInfo], clusters: &[topology::Cluster]) {
    use siliconfan_core::sysinfo::CoreType;
    for m in info.iter_mut() {
        if let Some(n) = m.id.strip_prefix("cpu.load.core") {
            m.role = Some(format!("load.core.{n}"));
            continue;
        }
        for c in clusters {
            let kind = if c.core_type == CoreType::Efficiency { "e" } else { "p" };
            if m.id == format!("cpu.freq.{}", c.policy) {
                m.role = Some(format!("clock.cluster.{kind}"));
                if let Some(name) = &c.name {
                    m.label = format!("{name} ×{} clock", c.cpus.len());
                }
            } else if m.id == format!("cpu.load.{}", c.policy) {
                m.role = Some(format!("load.cluster.{kind}"));
                if let Some(name) = &c.name {
                    m.label = format!("{name} ×{} load", c.cpus.len());
                }
            }
        }
    }
}

impl Backend for LinuxBackend {
    fn keep_fresh(&mut self, ids: &std::collections::HashSet<String>) {
        self.fresh = Some(ids.clone());
        if let Some((_, s)) = &mut self.smc {
            s.set_fresh(ids);
        }
    }

    fn discover(&mut self) -> Vec<MetricInfo> {
        self.sensors = hwmon::scan_hwmon(&self.sys.join("class/hwmon"));
        let policies = cpufreq::policies(&self.sys_cpu());
        if policies != self.policies {
            // Only reset the load baseline when the CPU topology changed.
            self.load = procstat::CpuLoad::new(policies.clone());
            self.policies = policies.clone();
        }

        let mut info: Vec<MetricInfo> = self.sensors.iter().map(|s| s.info.clone()).collect();
        info.extend(cpufreq::read_cpufreq(&self.sys_cpu()).into_iter().map(|(i, _)| i));
        info.extend(procstat::load_infos(&policies));
        info.extend(battery::read_battery(&self.power_supply()).into_iter().map(|(i, _)| i));
        info.extend(meminfo::mem_infos());
        self.clusters = topology::clusters(&self.sys_cpu());
        label_cpu_metrics(&mut info, &self.clusters);
        info.extend(self.discover_smc());
        // Keep the running baseline while the same stats file is still there.
        let found = ane::find_stats(&self.sys);
        if self.ane.as_ref().map(|(p, _)| p) != found.as_ref() {
            self.ane = found.map(|p| (p, ane::AneLoad::default()));
        }
        if self.ane.is_some() {
            info.extend(ane::ane_infos());
        }
        // One private trace instance for the daemon's life; retried at each rediscovery.
        if self.gpu.is_none() {
            self.gpu = gpu::GpuTrace::open(&self.sys.join("kernel/tracing"));
        }
        if self.gpu.is_some() {
            info.extend(gpu::gpu_infos());
        }
        info
    }

    fn system_info(&self) -> siliconfan_core::sysinfo::SystemInfo {
        let meminfo = fs::read_to_string(self.proc_.join("meminfo")).unwrap_or_default();
        let mut i = sysinfo::read_system_info(&self.dt, &self.sys_cpu(), &meminfo);
        i.smc = self.smc_status.clone();
        i
    }

    fn read(&mut self) -> Vec<Sample> {
        let mut out: Vec<Sample> = self
            .sensors
            .iter()
            .filter_map(|s| hwmon::read_sensor(s).map(|value| Sample { id: s.info.id.clone(), value }))
            .collect();
        out.extend(cpufreq::read_cpufreq(&self.sys_cpu()).into_iter().map(|(_, s)| s));
        out.extend(battery::read_battery(&self.power_supply()).into_iter().map(|(_, s)| s));
        if let Ok(stat) = fs::read_to_string(self.proc_.join("stat")) {
            out.extend(self.load.update(&stat));
        }
        if let Ok(mem) = fs::read_to_string(self.proc_.join("meminfo")) {
            out.extend(meminfo::parse_meminfo(&mem));
        }
        if let Some((path, load)) = self.ane.as_mut() {
            match fs::read_to_string(&*path).ok().as_deref().and_then(ane::parse_stats) {
                Some((busy, jobs)) => {
                    out.push(Sample { id: "ane.jobs".into(), value: jobs as f64 });
                    if let Some(v) = load.update(busy, std::time::Instant::now()) {
                        out.push(Sample { id: "ane.load".into(), value: v });
                    }
                }
                // Driver gone: no samples, found again at the next rediscovery.
                None => self.ane = None,
            }
        }
        if let Some(v) = self.gpu.as_mut().and_then(|g| g.read_load()) {
            out.push(Sample { id: "gpu.load".into(), value: v });
        }
        if let Some((port, sensors)) = self.smc.as_mut() {
            match sensors.read(port.as_mut()) {
                Ok(v) => out.extend(v),
                Err(e) => {
                    // Reopened at the next rediscovery; curves on these keys count as lost meanwhile.
                    self.smc_status = siliconfan_core::sysinfo::SmcStatus::Error { message: e.to_string() };
                    self.smc = None;
                }
            }
        }
        out
    }
}
pub mod fan;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_on_cpu_metrics() {
        let t = tempfile::tempdir().unwrap();
        let sys = t.path().join("sys");
        topology::tests::j493(&sys.join("devices/system/cpu"));
        let mut b = LinuxBackend::new(sys, t.path().join("proc"));
        let info = b.discover();
        let role = |id: &str| info.iter().find(|i| i.id == id).and_then(|i| i.role.clone());
        assert_eq!(role("cpu.freq.policy4").as_deref(), Some("clock.cluster.p"));
        assert_eq!(role("cpu.freq.policy0").as_deref(), Some("clock.cluster.e"));
        assert_eq!(role("cpu.load.policy4").as_deref(), Some("load.cluster.p"));
        assert_eq!(role("cpu.load.core5").as_deref(), Some("load.core.5"));
        let lab = info.iter().find(|i| i.id == "cpu.freq.policy4").unwrap().label.clone();
        assert_eq!(lab, "Avalanche ×4 clock");
    }

    fn backend_with(t: &std::path::Path, port: Option<smc::tests::FakeSmc>) -> LinuxBackend {
        let sys = t.join("sys");
        topology::tests::j493(&sys.join("devices/system/cpu"));
        LinuxBackend::with_smc(sys, t.join("proc"), Box::new(move || port.clone().map(|p| Box::new(smc::TextPort(p)) as Box<dyn smc::SmcPort>)))
    }

    #[test]
    fn no_accel_means_no_ane_metrics() {
        let t = tempfile::tempdir().unwrap();
        let mut b = backend_with(t.path(), None);
        assert!(!b.discover().iter().any(|i| i.id.starts_with("ane.")));
        assert!(!b.read().iter().any(|s| s.id.starts_with("ane.")));
    }

    #[test]
    fn vanishing_stats_drop_samples() {
        let t = tempfile::tempdir().unwrap();
        let dev = t.path().join("sys/class/accel/accel0/device");
        std::fs::create_dir_all(&dev).unwrap();
        std::fs::write(dev.join("ane_stats"), "busy_ns 100\njobs 3\n").unwrap();
        let mut b = backend_with(t.path(), None);
        let info = b.discover();
        assert!(info.iter().any(|i| i.id == "ane.load"));
        let v = b.read();
        assert_eq!(v.iter().find(|s| s.id == "ane.jobs").map(|s| s.value), Some(3.0));
        assert!(!v.iter().any(|s| s.id == "ane.load"), "no load on the first read");
        std::fs::write(dev.join("ane_stats"), "busy_ns 200\njobs 4\n").unwrap();
        assert!(b.read().iter().any(|s| s.id == "ane.load"));
        std::fs::remove_file(dev.join("ane_stats")).unwrap();
        assert!(!b.read().iter().any(|s| s.id.starts_with("ane.")));
    }

    #[test]
    fn backend_reports_gpu_load() {
        let t = tempfile::tempdir().unwrap();
        let tr = t.path().join("sys/kernel/tracing");
        let ev = tr.join("events/gpu_scheduler/drm_sched_job_run");
        std::fs::create_dir_all(&ev).unwrap();
        std::fs::write(ev.join("enable"), "0").unwrap();
        let mut b = backend_with(t.path(), None);
        let info = b.discover();
        let gpu = info.iter().find(|i| i.id == "gpu.load").expect("gpu.load listed");
        assert_eq!(gpu.role.as_deref(), Some("load.gpu"));
        let pipe = tr.join("instances").join(gpu::INSTANCE).join("trace_pipe");
        let mark = |ts: f64| format!("  siliconfand-7 [000] ..... {ts:.6}: tracing_mark_write: siliconfan\n");
        std::fs::write(&pipe, mark(10.0)).unwrap();
        assert!(!b.read().iter().any(|s| s.id == "gpu.load"), "baseline read");
        use std::io::Write;
        let run = "  vkcube-9 [001] ..... 10.500000: drm_sched_job_run: dev=gpu, fence=1:1, ring=r\n";
        std::fs::OpenOptions::new().append(true).open(&pipe).unwrap().write_all(format!("{run}{}", mark(11.0)).as_bytes()).unwrap();
        let v = b.read().into_iter().find(|s| s.id == "gpu.load").map(|s| s.value);
        assert!(v.is_some_and(|v| (v - 50.0).abs() < 1e-6), "{v:?}");
        b.discover(); // rediscovery keeps the running trace
        assert!(b.discover().iter().any(|i| i.id == "gpu.load"));
    }

    #[test]
    fn no_tracing_means_no_gpu_metric() {
        let t = tempfile::tempdir().unwrap();
        let mut b = backend_with(t.path(), None);
        assert!(!b.discover().iter().any(|i| i.id.starts_with("gpu.")));
        assert!(!b.read().iter().any(|s| s.id.starts_with("gpu.")));
    }

    #[test]
    fn no_device_means_no_smc_metrics() {
        let t = tempfile::tempdir().unwrap();
        let mut b = backend_with(t.path(), None);
        assert!(!b.discover().iter().any(|i| i.id.starts_with("smc.")));
        assert!(!b.read().iter().any(|s| s.id.starts_with("smc.")));
        assert_eq!(b.system_info().smc, siliconfan_core::sysinfo::SmcStatus::NotLoaded);
    }

    #[test]
    fn read_error_drops_samples_and_sets_status() {
        let t = tempfile::tempdir().unwrap();
        let f = smc::tests::fake();
        let fail = f.fail_reads.clone();
        let mut b = backend_with(t.path(), Some(f));
        assert!(b.discover().iter().any(|i| i.id == "smc.Tp01"));
        assert!(b.read().iter().any(|s| s.id == "smc.Tp01"));
        assert!(matches!(b.system_info().smc, siliconfan_core::sysinfo::SmcStatus::Active { keys: 3 }));
        *fail.lock().unwrap() = true;
        let v = b.read();
        assert!(!v.iter().any(|s| s.id.starts_with("smc.")));
        assert!(v.iter().any(|s| s.id.starts_with("cpu.freq")), "other sensors still read");
        assert!(matches!(b.system_info().smc, siliconfan_core::sysinfo::SmcStatus::Error { .. }));
    }
}
