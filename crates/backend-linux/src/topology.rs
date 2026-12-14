//! CPU clusters: which cpus, what core type, Apple's core name, max clock.
use std::fs;
use std::path::Path;

use siliconfan_core::chips::core_name;
use siliconfan_core::sysinfo::CoreType;

use crate::cpufreq::policies;

#[derive(Clone, PartialEq, Debug)]
pub struct Cluster {
    pub policy: String,
    pub cpus: Vec<usize>,
    pub name: Option<String>,
    pub core_type: CoreType,
    pub max_mhz: f64,
    pub governor: Option<String>,
}

/// `(implementer, part)` from `cpu<N>/regs/identification/midr_el1` (hex).
fn midr(sys_cpu: &Path, cpu: usize) -> Option<(u32, u32)> {
    let s = fs::read_to_string(sys_cpu.join(format!("cpu{cpu}/regs/identification/midr_el1"))).ok()?;
    let v = u64::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok()?;
    Some((((v >> 24) & 0xff) as u32, ((v >> 4) & 0xfff) as u32))
}

/// One entry per cpufreq policy, in policy order. Core type comes from the MIDR table;
/// when the part is unknown, the slowest cluster(s) count as efficiency (one cluster, or all
/// equally fast: performance).
pub fn clusters(sys_cpu: &Path) -> Vec<Cluster> {
    let mut out: Vec<(Cluster, bool)> = policies(sys_cpu)
        .into_iter()
        .map(|(policy, cpus)| {
            let max_mhz = fs::read_to_string(sys_cpu.join("cpufreq").join(&policy).join("cpuinfo_max_freq"))
                .ok()
                .and_then(|s| s.trim().parse::<f64>().ok())
                .map_or(0.0, |khz| khz / 1000.0);
            let governor = fs::read_to_string(sys_cpu.join("cpufreq").join(&policy).join("scaling_governor"))
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let known = cpus.first().and_then(|c| midr(sys_cpu, *c)).and_then(|(i, p)| core_name(i, p));
            let (name, core_type) = known.map_or((None, CoreType::Performance), |(n, t)| (Some(n.to_string()), t));
            (Cluster { policy, cpus, name, core_type, max_mhz, governor }, known.is_some())
        })
        .collect();
    let lowest = out.iter().map(|(c, _)| c.max_mhz).fold(f64::INFINITY, f64::min);
    let all_same = out.iter().all(|(c, _)| c.max_mhz == lowest);
    for (c, known) in out.iter_mut() {
        if !*known && !all_same && c.max_mhz == lowest {
            c.core_type = CoreType::Efficiency;
        }
    }
    out.into_iter().map(|(c, _)| c).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;

    /// `(policy, cpus, max_khz, midr)` per cluster.
    pub(crate) fn fixture(root: &Path, spec: &[(&str, &[usize], u64, &str)]) {
        for (policy, cpus, max, midr) in spec {
            let p = root.join("cpufreq").join(policy);
            fs::create_dir_all(&p).unwrap();
            let list: Vec<String> = cpus.iter().map(|c| c.to_string()).collect();
            fs::write(p.join("related_cpus"), list.join(" ") + "\n").unwrap();
            fs::write(p.join("cpuinfo_max_freq"), format!("{max}\n")).unwrap();
            fs::write(p.join("scaling_cur_freq"), format!("{max}\n")).unwrap();
            fs::write(p.join("scaling_governor"), "performance\n").unwrap();
            for c in *cpus {
                let id = root.join(format!("cpu{c}/regs/identification"));
                fs::create_dir_all(&id).unwrap();
                fs::write(id.join("midr_el1"), format!("{midr}\n")).unwrap();
            }
        }
    }

    pub(crate) fn j493(root: &Path) {
        fixture(root, &[
            ("policy0", &[0, 1, 2, 3], 2424000, "0x00000000611f0320"),
            ("policy4", &[4, 5, 6, 7], 3204000, "0x00000000611f0330"),
        ]);
    }

    #[test]
    fn j493_fixture() {
        let t = tempfile::tempdir().unwrap();
        j493(t.path());
        let c = clusters(t.path());
        assert_eq!(c.len(), 2);
        assert_eq!((c[0].name.as_deref(), c[0].core_type, c[0].max_mhz), (Some("Blizzard"), CoreType::Efficiency, 2424.0));
        assert_eq!((c[1].name.as_deref(), c[1].core_type, c[1].max_mhz), (Some("Avalanche"), CoreType::Performance, 3204.0));
        assert_eq!(c[1].cpus, vec![4, 5, 6, 7]);
        assert_eq!(c[0].governor.as_deref(), Some("performance"));
    }

    #[test]
    fn missing_governor_is_none() {
        let t = tempfile::tempdir().unwrap();
        j493(t.path());
        fs::remove_file(t.path().join("cpufreq/policy4/scaling_governor")).unwrap();
        assert_eq!(clusters(t.path())[1].governor, None);
    }

    #[test]
    fn unknown_parts_fall_back_to_clock() {
        let t = tempfile::tempdir().unwrap();
        fixture(t.path(), &[
            ("policy0", &[0, 1], 2000000, "0x00000000611f0ab0"),
            ("policy4", &[4, 5], 3000000, "0x00000000611f0ab0"),
        ]);
        let c = clusters(t.path());
        assert_eq!((c[0].name.clone(), c[0].core_type), (None, CoreType::Efficiency));
        assert_eq!((c[1].name.clone(), c[1].core_type), (None, CoreType::Performance));
    }

    #[test]
    fn three_clusters() {
        let t = tempfile::tempdir().unwrap();
        fixture(t.path(), &[
            ("policy0", &[0, 1], 2064000, "0x00000000611f0240"),
            ("policy2", &[2, 3, 4, 5], 3228000, "0x00000000611f0250"),
            ("policy6", &[6, 7, 8, 9], 3228000, "0x00000000611f0250"),
        ]);
        let c = clusters(t.path());
        let types: Vec<CoreType> = c.iter().map(|c| c.core_type).collect();
        assert_eq!(types, vec![CoreType::Efficiency, CoreType::Performance, CoreType::Performance]);
        assert_eq!(c[1].name.as_deref(), Some("Firestorm"));
    }
}
