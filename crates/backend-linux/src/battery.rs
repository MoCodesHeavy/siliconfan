use std::fs;
use std::path::Path;

use siliconfan_core::metric::{Group, MetricInfo, Sample, Unit};

/// Battery voltage/current/power/temp from `<ps_root>/macsmc-battery/uevent`.
pub fn read_battery(ps_root: &Path) -> Vec<(MetricInfo, Sample)> {
    let Ok(text) = fs::read_to_string(ps_root.join("macsmc-battery/uevent")) else { return Vec::new() };
    let fields = [
        ("POWER_SUPPLY_VOLTAGE_NOW", "battery.voltage", "Battery voltage", Group::Voltage, Unit::Volt, 1e-6),
        ("POWER_SUPPLY_CURRENT_NOW", "battery.current", "Battery current", Group::Current, Unit::Ampere, 1e-6),
        ("POWER_SUPPLY_POWER_NOW", "battery.power", "Battery power", Group::Power, Unit::Watt, 1e-6),
        ("POWER_SUPPLY_TEMP", "battery.temp", "Battery temperature", Group::Temperature, Unit::Celsius, 0.1),
    ];
    let mut out = Vec::new();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let Some((_, id, label, group, unit, scale)) = fields.iter().find(|f| f.0 == k) else { continue };
        let Ok(raw) = v.trim().parse::<f64>() else { continue };
        out.push((
            MetricInfo::new(*id, *label, *group, *unit),
            Sample { id: (*id).into(), value: raw * scale },
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn battery_parses_uevent() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("macsmc-battery");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("uevent"), "POWER_SUPPLY_NAME=macsmc-battery\nPOWER_SUPPLY_VOLTAGE_NOW=12384000\nPOWER_SUPPLY_CURRENT_NOW=2548000\nPOWER_SUPPLY_POWER_NOW=31554000\nPOWER_SUPPLY_TEMP=356\n").unwrap();
        let v = read_battery(t.path());
        let g = |id: &str| v.iter().find(|(i, _)| i.id == id).map(|(_, s)| s.value).unwrap();
        assert!((g("battery.voltage") - 12.384).abs() < 1e-9);
        assert!((g("battery.current") - 2.548).abs() < 1e-9);
        assert!((g("battery.power") - 31.554).abs() < 1e-9);
        assert!((g("battery.temp") - 35.6).abs() < 1e-9);
    }

    #[test]
    fn no_battery_gives_nothing() {
        assert!(read_battery(std::path::Path::new("/nonexistent/siliconfan")).is_empty());
    }
}
