use std::collections::HashMap;

use crate::metric::{Group, MetricInfo, Sample, Unit};

type Pick = fn(&MetricInfo) -> bool;

/// Adds aggregate metrics: `cpu.die.max`, `gpu.die.max` (temps labelled "CPU …"/"GPU …")
/// and `temp.max` (all temps); `cpu.power` "CPU power", the sum of the per-cluster
/// "CPU power (…)" metrics, unless a metric is already called "CPU power" ("CPU + Neural Engine
/// power" when a part is a rail shared with the ANE, as PP0b on M2). A derived metric is
/// omitted when it has no source samples.
pub fn derive(info: &[MetricInfo], samples: &[Sample]) -> (Vec<MetricInfo>, Vec<Sample>) {
    let values: HashMap<&str, f64> = samples.iter().map(|s| (s.id.as_str(), s.value)).collect();
    let temps: Vec<(&MetricInfo, f64)> = info
        .iter()
        .filter(|i| i.group == Group::Temperature)
        .filter_map(|i| values.get(i.id.as_str()).map(|v| (i, *v)))
        .collect();

    let specs: [(&str, &str, Pick); 3] = [
        ("cpu.die.max", "CPU die (hottest)", |i| i.label.starts_with("CPU ")),
        ("gpu.die.max", "GPU die (hottest)", |i| i.label.starts_with("GPU ")),
        ("temp.max", "Hottest sensor", |_| true),
    ];

    let mut out_info = Vec::new();
    let mut out = Vec::new();
    for (id, label, pick) in specs {
        let max = temps.iter().filter(|(i, _)| pick(i)).map(|(_, v)| *v).reduce(f64::max);
        if let Some(v) = max {
            let mut m = MetricInfo::new(id, label, Group::Temperature, Unit::Celsius);
            m.role = Some(id.into());
            out_info.push(m);
            out.push(Sample { id: id.into(), value: v });
        }
    }
    let has_cpu_power = info.iter().any(|i| i.label.eq_ignore_ascii_case("cpu power"));
    let parts: Vec<&MetricInfo> = info.iter().filter(|i| i.group == Group::Power && i.label.starts_with("CPU power (")).collect();
    let clusters = parts.iter().filter_map(|i| values.get(i.id.as_str()).copied()).reduce(|a, b| a + b);
    if let (false, Some(v)) = (has_cpu_power, clusters) {
        let label = if parts.iter().any(|i| i.label.contains("Neural Engine")) { "CPU + Neural Engine power" } else { "CPU power" };
        let mut m = MetricInfo::new("cpu.power", label, Group::Power, Unit::Watt);
        m.role = Some("power.cpu".into());
        out_info.push(m);
        out.push(Sample { id: "cpu.power".into(), value: v });
    }
    (out_info, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metric::{Group, MetricInfo, Sample, Unit};

    fn temp(id: &str, label: &str) -> MetricInfo {
        MetricInfo::new(id, label, Group::Temperature, Unit::Celsius)
    }
    fn s(id: &str, v: f64) -> Sample {
        Sample { id: id.into(), value: v }
    }
    fn val(samples: &[Sample], id: &str) -> Option<f64> {
        samples.iter().find(|s| s.id == id).map(|s| s.value)
    }

    #[test]
    fn cpu_max_from_cpu_labels_only() {
        let info = vec![temp("a", "CPU P-core 1"), temp("b", "CPU E-core 1"), temp("c", "NAND Flash Temperature"), temp("d", "GPU 1")];
        let samples = vec![s("a", 70.), s("b", 60.), s("c", 90.), s("d", 65.)];
        let (dinfo, ds) = derive(&info, &samples);
        assert_eq!(val(&ds, "cpu.die.max"), Some(70.));
        assert_eq!(val(&ds, "gpu.die.max"), Some(65.));
        assert!(dinfo.iter().any(|i| i.id == "cpu.die.max" && i.label == "CPU die (hottest)"));
    }

    #[test]
    fn no_cpu_sensors_omits_cpu_die_max() {
        let info = vec![temp("c", "NAND Flash Temperature")];
        let (dinfo, ds) = derive(&info, &[s("c", 50.)]);
        assert_eq!(val(&ds, "cpu.die.max"), None);
        assert_eq!(val(&ds, "gpu.die.max"), None);
        assert!(!dinfo.iter().any(|i| i.id == "cpu.die.max"));
    }

    #[test]
    fn cpu_sensor_without_sample_omits_cpu_die_max() {
        let info = vec![temp("a", "CPU P-core 1")];
        let (_, ds) = derive(&info, &[]);
        assert_eq!(val(&ds, "cpu.die.max"), None);
    }

    #[test]
    fn temp_max_over_all_temps() {
        let info = vec![temp("a", "CPU P-core 1"), temp("c", "NAND Flash Temperature")];
        let (_, ds) = derive(&info, &[s("a", 70.), s("c", 90.)]);
        assert_eq!(val(&ds, "temp.max"), Some(90.));
    }

    fn watt(id: &str, label: &str) -> MetricInfo {
        MetricInfo::new(id, label, Group::Power, Unit::Watt)
    }

    #[test]
    fn cpu_power_sums_the_clusters() {
        let info = vec![watt("p", "CPU power (performance cores)"), watt("e", "CPU power (efficiency cores)"), watt("g", "GPU power")];
        let (dinfo, ds) = derive(&info, &[s("p", 12.), s("e", 2.), s("g", 1.)]);
        assert_eq!(val(&ds, "cpu.power"), Some(14.));
        let m = dinfo.iter().find(|i| i.id == "cpu.power").unwrap();
        assert_eq!((m.label.as_str(), m.group, m.unit), ("CPU power", Group::Power, Unit::Watt));
    }

    #[test]
    fn cpu_power_says_when_it_includes_the_neural_engine() {
        let info = vec![watt("p", "CPU power (P-cores + Neural Engine)"), watt("e", "CPU power (efficiency cores)")];
        let (dinfo, ds) = derive(&info, &[s("p", 1.8), s("e", 0.4)]);
        assert!((val(&ds, "cpu.power").unwrap() - 2.2).abs() < 1e-9);
        let m = dinfo.iter().find(|i| i.id == "cpu.power").unwrap();
        assert_eq!((m.label.as_str(), m.role.as_deref()), ("CPU + Neural Engine power", Some("power.cpu")));
    }

    #[test]
    fn no_cpu_power_sum_when_a_cpu_power_already_exists() {
        // e.g. the owner named a key "CPU Power" in Identify sensors: don't add a second one.
        let info = vec![watt("p", "CPU power (performance cores)"), watt("x", "CPU Power")];
        let (_, ds) = derive(&info, &[s("p", 12.), s("x", 13.)]);
        assert_eq!(val(&ds, "cpu.power"), None);
    }

    #[test]
    fn no_cpu_power_without_cluster_samples() {
        let (_, ds) = derive(&[watt("p", "CPU power (performance cores)")], &[]);
        assert_eq!(val(&ds, "cpu.power"), None);
    }
}
