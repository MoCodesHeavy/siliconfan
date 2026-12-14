//! Stable "what is this reading" names, so the UI is the same on any Mac and OS.
use std::collections::BTreeMap;

use crate::config::SensorName;
use crate::metric::{Group, MetricInfo, Unit};

/// Relabels `smc.<KEY>` metrics with the owner's confirmed names (before `assign`/`derive`,
/// which work from labels).
pub fn apply_sensor_names(info: &mut [MetricInfo], names: &BTreeMap<String, SensorName>) {
    for m in info.iter_mut() {
        if let Some(n) = m.id.strip_prefix("smc.").and_then(|k| names.get(k)) {
            m.label = n.label.trim().to_string();
        }
    }
}

/// Sets `role` where it is `None` and a rule matches; never overwrites a backend's role.
pub fn assign(info: &mut [MetricInfo]) {
    for m in info.iter_mut().filter(|m| m.role.is_none()) {
        m.role = rule(m).map(String::from);
    }
}

fn rule(m: &MetricInfo) -> Option<&'static str> {
    let by_label = [
        ("total system power", "power.system"),
        ("heatpipe power", "power.heatpipe"),
        ("ac input power", "power.ac_in"),
        ("ac input current", "current.ac_in"),
        ("cpu power", "power.cpu"),
        ("gpu power", "power.gpu"),
        ("ane power", "power.ane"),
        ("dram power", "power.dram"),
    ];
    let label = m.label.to_ascii_lowercase();
    if let Some((_, r)) = by_label.iter().find(|(l, _)| *l == label) {
        return Some(r);
    }
    if m.group == Group::Fan && m.unit == Unit::Rpm {
        if m.id.ends_with("-target") {
            return Some("fan.target");
        }
        if !m.id.ends_with("-min") && !m.id.ends_with("-max") {
            return Some("fan.actual");
        }
    }
    match m.id.as_str() {
        "mem.used" => Some("mem.used"),
        "mem.total" => Some("mem.total"),
        "battery.power" => Some("power.battery"),
        "cpu.die.max" => Some("cpu.die.max"),
        "gpu.die.max" => Some("gpu.die.max"),
        "temp.max" => Some("temp.max"),
        "fan.controlling" => Some("fan.controlling"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn role_of(id: &str, label: &str, group: Group, unit: Unit) -> Option<String> {
        let mut v = vec![MetricInfo::new(id, label, group, unit)];
        assign(&mut v);
        v.remove(0).role
    }

    #[test]
    fn smc_labels_get_power_roles() {
        assert_eq!(role_of("hwmon.macsmc_hwmon.total-system-power", "Total System Power", Group::Power, Unit::Watt).as_deref(), Some("power.system"));
        assert_eq!(role_of("hwmon.macsmc_hwmon.heatpipe-power", "Heatpipe Power", Group::Power, Unit::Watt).as_deref(), Some("power.heatpipe"));
        assert_eq!(role_of("hwmon.macsmc_hwmon.ac-input-current", "AC Input Current", Group::Current, Unit::Ampere).as_deref(), Some("current.ac_in"));
        assert_eq!(role_of("x", "gpu power", Group::Power, Unit::Watt).as_deref(), Some("power.gpu"));
    }

    #[test]
    fn fan_input_and_target_roles() {
        assert_eq!(role_of("hwmon.macsmc_hwmon.fan", "Fan", Group::Fan, Unit::Rpm).as_deref(), Some("fan.actual"));
        assert_eq!(role_of("hwmon.macsmc_hwmon.fan-target", "Fan target", Group::Fan, Unit::Rpm).as_deref(), Some("fan.target"));
        assert_eq!(role_of("hwmon.macsmc_hwmon.fan-min", "Fan min", Group::Fan, Unit::Rpm), None);
    }

    #[test]
    fn backend_role_is_kept() {
        let mut m = MetricInfo::new("x", "Heatpipe Power", Group::Power, Unit::Watt);
        m.role = Some("clock.cluster.p".into());
        let mut v = vec![m];
        assign(&mut v);
        assert_eq!(v[0].role.as_deref(), Some("clock.cluster.p"));
    }

    #[test]
    fn unknown_stays_none() {
        assert_eq!(role_of("hwmon.macsmc_hwmon.nand", "NAND Flash Temperature", Group::Temperature, Unit::Celsius), None);
    }

    #[test]
    fn id_roles() {
        assert_eq!(role_of("mem.used", "Memory used", Group::Memory, Unit::Bytes).as_deref(), Some("mem.used"));
        assert_eq!(role_of("battery.power", "Battery power", Group::Power, Unit::Watt).as_deref(), Some("power.battery"));
        assert_eq!(role_of("fan.controlling", "SiliconFan in control", Group::Fan, Unit::Percent).as_deref(), Some("fan.controlling"));
    }

    fn names(pairs: &[(&str, &str)]) -> std::collections::BTreeMap<String, crate::config::SensorName> {
        pairs.iter().map(|(k, l)| (k.to_string(), crate::config::SensorName { label: l.to_string() })).collect()
    }

    #[test]
    fn confirmed_name_sets_label_and_role() {
        let mut v = vec![MetricInfo::new("smc.Tp0Y", "Tp0Y", Group::Power, Unit::Watt)];
        apply_sensor_names(&mut v, &names(&[("Tp0Y", "CPU Power")]));
        assign(&mut v);
        assert_eq!((v[0].label.as_str(), v[0].role.as_deref()), ("CPU Power", Some("power.cpu")));
    }

    #[test]
    fn two_keys_may_share_a_confirmed_role() {
        let mut v = vec![
            MetricInfo::new("smc.PZ1G", "PZ1G", Group::Power, Unit::Watt),
            MetricInfo::new("smc.PZ2G", "PZ2G", Group::Power, Unit::Watt),
            MetricInfo::new("hwmon.x.y", "PZ1G", Group::Power, Unit::Watt),
        ];
        apply_sensor_names(&mut v, &names(&[("PZ1G", "GPU Power"), ("PZ2G", "GPU Power")]));
        assign(&mut v);
        assert_eq!(v[0].role.as_deref(), Some("power.gpu"));
        assert_eq!(v[1].role.as_deref(), Some("power.gpu"));
        assert_eq!(v[2].label, "PZ1G", "only smc.<KEY> ids are renamed");
    }
}
