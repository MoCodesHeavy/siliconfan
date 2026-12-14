use std::fs;
use std::path::Path;

use siliconfan_core::metric::{Group, MetricInfo, Sample, Unit};

fn read_num(p: &Path) -> Option<f64> {
    fs::read_to_string(p).ok()?.trim().parse().ok()
}

/// `"0 1 2 3"` -> `"0-3"` when contiguous, else `"0,2,5"`.
fn cpu_range(cpus: &[usize]) -> String {
    match (cpus.first(), cpus.last()) {
        (Some(a), Some(b)) if b - a + 1 == cpus.len() && cpus.len() > 1 => format!("{a}-{b}"),
        _ => cpus.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(","),
    }
}

/// `(policyN, cpus)` for every cpufreq policy under `sys_cpu` (normally `/sys/devices/system/cpu`).
pub fn policies(sys_cpu: &Path) -> Vec<(String, Vec<usize>)> {
    let Ok(entries) = fs::read_dir(sys_cpu.join("cpufreq")) else { return Vec::new() };
    let mut out: Vec<(String, Vec<usize>)> = entries
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("policy"))
        .map(|n| {
            let cpus = fs::read_to_string(sys_cpu.join("cpufreq").join(&n).join("related_cpus"))
                .unwrap_or_default()
                .split_whitespace()
                .filter_map(|c| c.parse().ok())
                .collect();
            (n, cpus)
        })
        .collect();
    out.sort_by_key(|(n, _)| n.trim_start_matches("policy").parse::<u32>().unwrap_or(u32::MAX));
    out
}

/// Current and max clock (MHz) per cpufreq policy.
pub fn read_cpufreq(sys_cpu: &Path) -> Vec<(MetricInfo, Sample)> {
    let mut out = Vec::new();
    for (policy, cpus) in policies(sys_cpu) {
        let dir = sys_cpu.join("cpufreq").join(&policy);
        let n = policy.trim_start_matches("policy");
        let label = format!("CPU cluster {n} clock (cpus {})", cpu_range(&cpus));
        for (suffix, file, lab) in [("", "scaling_cur_freq", label.clone()), ("-max", "cpuinfo_max_freq", format!("{label} max"))] {
            if let Some(khz) = read_num(&dir.join(file)) {
                let id = format!("cpu.freq.{policy}{suffix}");
                out.push((
                    MetricInfo::new(id.clone(), lab, Group::Clock, Unit::MHz),
                    Sample { id, value: khz / 1000.0 },
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn cpufreq_reads_clusters() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("cpufreq/policy0");
        fs::create_dir_all(&p).unwrap();
        fs::write(p.join("related_cpus"), "0 1 2 3\n").unwrap();
        fs::write(p.join("scaling_cur_freq"), "2424000\n").unwrap();
        fs::write(p.join("cpuinfo_max_freq"), "2424000\n").unwrap();
        let v = read_cpufreq(t.path());
        let cur = v.iter().find(|(i, _)| i.id == "cpu.freq.policy0").unwrap();
        assert_eq!(cur.1.value, 2424.);
        assert!(cur.0.label.contains("cpus 0-3"), "{}", cur.0.label);
        let max = v.iter().find(|(i, _)| i.id == "cpu.freq.policy0-max").unwrap();
        assert_eq!(max.1.value, 2424.);
    }

    #[test]
    fn policies_lists_cpus() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("cpufreq/policy4");
        fs::create_dir_all(&p).unwrap();
        fs::write(p.join("related_cpus"), "4 5 6 7\n").unwrap();
        assert_eq!(policies(t.path()), vec![("policy4".to_string(), vec![4, 5, 6, 7])]);
    }
}
