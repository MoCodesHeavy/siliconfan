//! The handful of numbers every mini view needs (tray, mini window, taskbar widget).
use crate::control::FanMode;
use crate::ipc::FanStatus;
use crate::metric::{MetricInfo, Sample};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Snapshot {
    pub fan_rpm: Option<f64>,
    pub fan_max: Option<f64>,
    pub cpu_die: Option<f64>,
    pub temp_max: Option<f64>,
    pub power_system: Option<f64>,
    /// SiliconFan (not Apple) drives at least one fan.
    pub controlling: bool,
}

impl Snapshot {
    /// The present values, keyed by name (`controlling` excluded).
    pub fn pairs(&self) -> Vec<(&'static str, f64)> {
        [
            ("fan_rpm", self.fan_rpm),
            ("fan_max", self.fan_max),
            ("cpu_die", self.cpu_die),
            ("temp_max", self.temp_max),
            ("power_system", self.power_system),
        ]
        .into_iter()
        .filter_map(|(k, v)| v.map(|v| (k, v)))
        .collect()
    }
}

pub fn snapshot(info: &[MetricInfo], samples: &[Sample], fans: &[FanStatus]) -> Snapshot {
    let by_role = |role: &str| {
        let id = &info.iter().find(|m| m.role.as_deref() == Some(role))?.id;
        samples.iter().find(|s| &s.id == id).map(|s| s.value)
    };
    Snapshot {
        fan_rpm: by_role("fan.actual"),
        fan_max: fans.first().map(|f| f.max),
        cpu_die: by_role("cpu.die.max"),
        temp_max: by_role("temp.max"),
        power_system: by_role("power.system"),
        controlling: fans.iter().any(|f| matches!(f.mode, FanMode::Manual { .. })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve::TargetDecision;
    use crate::metric::{Group, Unit};

    fn m(id: &str, role: &str, g: Group, u: Unit) -> MetricInfo {
        MetricInfo { role: Some(role.into()), ..MetricInfo::new(id, id, g, u) }
    }
    fn s(id: &str, v: f64) -> Sample {
        Sample { id: id.into(), value: v }
    }

    #[test]
    fn picks_values_by_role() {
        let info = vec![
            m("hwmon.x.fan", "fan.actual", Group::Fan, Unit::Rpm),
            m("cpu.die.max", "cpu.die.max", Group::Temperature, Unit::Celsius),
            m("temp.max", "temp.max", Group::Temperature, Unit::Celsius),
            m("hwmon.x.total", "power.system", Group::Power, Unit::Watt),
        ];
        let samples = vec![s("hwmon.x.fan", 4500.), s("cpu.die.max", 61.5), s("temp.max", 70.), s("hwmon.x.total", 12.3)];
        let fans = vec![FanStatus {
            index: 0,
            mode: FanMode::Manual { rpm: 4500., apple_at_takeover: 0. },
            decision: TargetDecision { rpm: 4500., apple: 0., per_curve: Vec::new() },
            apple_target: None,
            min: 1200.,
            max: 7199.,
            ramp_hold_s: None,
        }];
        let snap = snapshot(&info, &samples, &fans);
        assert_eq!(
            snap,
            Snapshot { fan_rpm: Some(4500.), fan_max: Some(7199.), cpu_die: Some(61.5), temp_max: Some(70.), power_system: Some(12.3), controlling: true }
        );
    }

    #[test]
    fn missing_roles_are_none() {
        assert_eq!(snapshot(&[], &[], &[]), Snapshot::default());
    }

    #[test]
    fn pairs_skip_missing() {
        let snap = Snapshot { fan_rpm: Some(1200.), ..Snapshot::default() };
        assert_eq!(snap.pairs(), vec![("fan_rpm", 1200.)]);
    }
}
