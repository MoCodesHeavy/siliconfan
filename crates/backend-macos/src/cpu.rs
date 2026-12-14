//! CPU clusters and loads from `hw.perflevel*` and per-core tick counters.

use siliconfan_core::sysinfo::CoreType;

use crate::os::{CpuTicks, PerfLevel};

/// A CPU cluster, named like a Linux cpufreq policy (`policy<first cpu>`).
#[derive(Clone, PartialEq, Debug)]
pub struct Cluster {
    pub policy: String,
    pub cpus: Vec<usize>,
    pub core_type: CoreType,
    /// Core microarchitecture ("Blizzard"), when the SoC is known.
    pub name: Option<String>,
}

/// Core names by SoC (macOS has no MIDR to read; same names as `core::chips::core_name`).
fn core_names(soc: Option<&str>) -> Option<(&'static str, &'static str)> {
    Some(match soc? {
        "t8103" | "t6000" | "t6001" | "t6002" => ("Icestorm", "Firestorm"),
        "t8112" | "t6020" | "t6021" | "t6022" => ("Blizzard", "Avalanche"),
        _ => return None,
    })
}

/// Efficiency cores first, so CPUs 0–3 are `policy0` on the M2 as on Fedora (the Mac session
/// confirms macOS numbers its CPUs the same way).
pub fn cluster_policies(levels: &[PerfLevel], soc: Option<&str>) -> Vec<Cluster> {
    let names = core_names(soc);
    let mut sorted: Vec<&PerfLevel> = levels.iter().collect();
    sorted.sort_by_key(|l| l.core_type != CoreType::Efficiency);
    let mut first = 0;
    sorted
        .into_iter()
        .map(|l| {
            let cpus: Vec<usize> = (first..first + l.cpus).collect();
            let c = Cluster {
                policy: format!("policy{first}"),
                cpus,
                core_type: l.core_type,
                name: names.map(|(e, p)| if l.core_type == CoreType::Efficiency { e } else { p }.to_string()),
            };
            first += l.cpus;
            c
        })
        .collect()
}

/// `"Avalanche ×4 clock"`, as on Fedora.
pub fn cluster_label(core_name: &str, cores: usize) -> String {
    format!("{core_name} ×{cores} clock")
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct CpuLoads {
    /// Percent per core, in CPU order; empty when there is no tick change to measure.
    pub cores: Vec<f64>,
    pub total: Option<f64>,
    /// `(policy, percent)`.
    pub clusters: Vec<(String, f64)>,
}

fn busy_total(prev: &CpuTicks, now: &CpuTicks) -> (u64, u64) {
    let d = |a: u64, b: u64| b.saturating_sub(a);
    let busy = d(prev.user, now.user) + d(prev.system, now.system) + d(prev.nice, now.nice);
    (busy, busy + d(prev.idle, now.idle))
}

/// Busy share of the ticks between two snapshots.
pub fn loads(prev: &[CpuTicks], now: &[CpuTicks], clusters: &[Cluster]) -> CpuLoads {
    if prev.len() != now.len() {
        return CpuLoads::default();
    }
    let d: Vec<(u64, u64)> = prev.iter().zip(now).map(|(p, n)| busy_total(p, n)).collect();
    if d.iter().all(|(_, t)| *t == 0) {
        return CpuLoads::default();
    }
    let pct = |(b, t): (u64, u64)| if t == 0 { 0.0 } else { b as f64 * 100.0 / t as f64 };
    let sum = |ix: &mut dyn Iterator<Item = usize>| ix.filter_map(|i| d.get(i)).fold((0, 0), |a, x| (a.0 + x.0, a.1 + x.1));
    CpuLoads {
        cores: d.iter().map(|x| pct(*x)).collect(),
        total: Some(pct(sum(&mut (0..d.len())))),
        clusters: clusters.iter().map(|c| (c.policy.clone(), pct(sum(&mut c.cpus.iter().copied())))).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::os::{CpuTicks, PerfLevel};
    use siliconfan_core::sysinfo::CoreType;

    #[test]
    fn cluster_order_e_first() {
        let levels = [PerfLevel { core_type: CoreType::Performance, cpus: 4 }, PerfLevel { core_type: CoreType::Efficiency, cpus: 4 }];
        let c = cluster_policies(&levels, Some("t8112"));
        assert_eq!(c.len(), 2);
        assert_eq!((c[0].policy.as_str(), c[0].cpus.clone(), c[0].core_type), ("policy0", vec![0, 1, 2, 3], CoreType::Efficiency));
        assert_eq!((c[1].policy.as_str(), c[1].cpus.clone(), c[1].core_type), ("policy4", vec![4, 5, 6, 7], CoreType::Performance));
        assert_eq!(c[0].name.as_deref(), Some("Blizzard"));
        assert_eq!(cluster_label(c[1].name.as_deref().unwrap(), 4), "Avalanche ×4 clock");
        assert_eq!(cluster_policies(&levels, None)[1].name, None);
    }

    #[test]
    fn loads_from_tick_deltas() {
        let t = |busy: u64, idle: u64| CpuTicks { user: busy, system: 0, idle, nice: 0 };
        let prev = [t(0, 0), t(0, 0)];
        let now = [t(50, 50), t(100, 0)];
        let clusters = [Cluster { policy: "policy0".into(), cpus: vec![0, 1], core_type: CoreType::Efficiency, name: None }];
        let l = loads(&prev, &now, &clusters);
        assert_eq!(l.cores, vec![50.0, 100.0]);
        assert_eq!(l.total, Some(75.0));
        assert_eq!(l.clusters, vec![("policy0".to_string(), 75.0)]);
    }

    #[test]
    fn no_tick_change_is_no_load_reading() {
        let t = CpuTicks::default();
        let l = loads(&[t], &[t], &[]);
        assert!(l.cores.is_empty() && l.total.is_none());
    }
}
