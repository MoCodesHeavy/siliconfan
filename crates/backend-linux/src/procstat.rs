use std::collections::HashMap;

use siliconfan_core::metric::{Group, MetricInfo, Sample, Unit};

/// (busy, total) jiffies for one `cpu…` line; idle + iowait count as not busy.
fn parse_line(fields: &[u64]) -> (u64, u64) {
    let total: u64 = fields.iter().take(8).sum();
    let idle = fields.get(3).copied().unwrap_or(0) + fields.get(4).copied().unwrap_or(0);
    (total - idle.min(total), total)
}

fn parse(stat: &str) -> HashMap<String, (u64, u64)> {
    stat.lines()
        .filter(|l| l.starts_with("cpu"))
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let name = it.next()?.to_string();
            let nums: Vec<u64> = it.filter_map(|x| x.parse().ok()).collect();
            Some((name, parse_line(&nums)))
        })
        .collect()
}

/// CPU load % per cpufreq policy plus total, from successive `/proc/stat` snapshots.
pub struct CpuLoad {
    policies: Vec<(String, Vec<usize>)>,
    prev: Option<HashMap<String, (u64, u64)>>,
}

impl CpuLoad {
    pub fn new(policies: Vec<(String, Vec<usize>)>) -> CpuLoad {
        CpuLoad { policies, prev: None }
    }

    /// Empty on the first call (no delta yet).
    pub fn update(&mut self, proc_stat: &str) -> Vec<Sample> {
        let now = parse(proc_stat);
        let Some(prev) = self.prev.replace(now.clone()) else { return Vec::new() };
        let delta = |names: &[String]| -> Option<f64> {
            let (mut busy, mut total) = (0u64, 0u64);
            for n in names {
                let (b1, t1) = now.get(n)?;
                let (b0, t0) = prev.get(n)?;
                busy += b1.saturating_sub(*b0);
                total += t1.saturating_sub(*t0);
            }
            (total > 0).then(|| busy as f64 * 100.0 / total as f64)
        };
        let mut out = Vec::new();
        if let Some(v) = delta(&["cpu".to_string()]) {
            out.push(Sample { id: "cpu.load.total".into(), value: v });
        }
        for (policy, cpus) in &self.policies {
            let names: Vec<String> = cpus.iter().map(|c| format!("cpu{c}")).collect();
            if let Some(v) = delta(&names) {
                out.push(Sample { id: format!("cpu.load.{policy}"), value: v });
            }
        }
        for c in self.policies.iter().flat_map(|(_, cpus)| cpus) {
            if let Some(v) = delta(&[format!("cpu{c}")]) {
                out.push(Sample { id: format!("cpu.load.core{c}"), value: v });
            }
        }
        out
    }
}

/// Metric descriptions for the ids `CpuLoad::update` produces.
pub fn load_infos(policies: &[(String, Vec<usize>)]) -> Vec<MetricInfo> {
    let mk = |id: String, label: String| MetricInfo::new(id, label, Group::Load, Unit::Percent);
    let mut v = vec![mk("cpu.load.total".into(), "CPU load (all)".into())];
    for (p, _) in policies {
        v.push(mk(format!("cpu.load.{p}"), format!("CPU cluster {} load", p.trim_start_matches("policy"))));
    }
    for c in policies.iter().flat_map(|(_, cpus)| cpus) {
        v.push(mk(format!("cpu.load.core{c}"), format!("CPU {c} load")));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    // fields: user nice system idle iowait irq softirq steal
    const A: &str = "cpu  10 0 10 80 0 0 0 0\ncpu0 10 0 10 80 0 0 0 0\nintr 1\n";
    const B: &str = "cpu  40 0 30 130 0 0 0 0\ncpu0 40 0 30 130 0 0 0 0\nintr 1\n";

    fn val(v: &[Sample], id: &str) -> Option<f64> {
        v.iter().find(|s| s.id == id).map(|s| s.value)
    }

    #[test]
    fn cpu_load_needs_two_samples() {
        let mut l = CpuLoad::new(vec![("policy0".into(), vec![0])]);
        assert!(l.update(A).is_empty());
    }

    #[test]
    fn cpu_load_percent() {
        let mut l = CpuLoad::new(vec![("policy0".into(), vec![0])]);
        l.update(A);
        let v = l.update(B);
        assert_eq!(val(&v, "cpu.load.policy0"), Some(50.0));
        assert_eq!(val(&v, "cpu.load.total"), Some(50.0));
    }

    #[test]
    fn per_core_load() {
        let mut l = CpuLoad::new(vec![("policy0".into(), vec![0])]);
        l.update(A);
        assert_eq!(val(&l.update(B), "cpu.load.core0"), Some(50.0));
        assert!(load_infos(&[("policy0".into(), vec![0])]).iter().any(|i| i.id == "cpu.load.core0" && i.label == "CPU 0 load"));
    }

    #[test]
    fn iowait_counts_as_idle() {
        let a = "cpu0 0 0 0 0 0 0 0 0\n";
        let b = "cpu0 25 0 0 25 50 0 0 0\n";
        let mut l = CpuLoad::new(vec![("policy0".into(), vec![0])]);
        l.update(a);
        assert_eq!(val(&l.update(b), "cpu.load.policy0"), Some(25.0));
    }
}
