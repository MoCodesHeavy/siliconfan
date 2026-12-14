use siliconfan_core::metric::Unit;

/// Human-readable value with unit, e.g. `"47.4 °C"`, `"6.35 GiB"`.
pub fn format_value(v: f64, unit: Unit) -> String {
    match unit {
        Unit::Celsius => format!("{v:.1} °C"),
        Unit::Watt => format!("{v:.2} W"),
        Unit::Ampere => format!("{v:.2} A"),
        Unit::Volt => format!("{v:.2} V"),
        Unit::MHz => format!("{v:.0} MHz"),
        Unit::Rpm => format!("{v:.0} RPM"),
        Unit::Count => format!("{v:.0}"),
        Unit::BytesPerSecond if v >= 1e9 => format!("{:.1} GB/s", v / 1e9),
        Unit::BytesPerSecond => format!("{:.0} MB/s", v / 1e6),
        Unit::Percent => format!("{v:.0} %"),
        Unit::Bytes => {
            let units = ["B", "KiB", "MiB", "GiB", "TiB"];
            let mut x = v;
            let mut i = 0;
            while x >= 1024.0 && i < units.len() - 1 {
                x /= 1024.0;
                i += 1;
            }
            if x.fract() == 0.0 {
                format!("{x:.0} {}", units[i])
            } else {
                format!("{x:.2} {}", units[i])
            }
        }
    }
}

/// Human-readable lines describing what the fan controller is doing.
pub fn format_fan_status(s: &siliconfan_core::ipc::FanStatus) -> Vec<String> {
    use siliconfan_core::control::FanMode;
    use siliconfan_core::curve::CurveState;
    let mut out = vec![match s.mode {
        FanMode::Apple => "mode: Apple in charge".to_string(),
        FanMode::Manual { rpm, apple_at_takeover } => {
            format!("mode: controlling at {rpm:.0} RPM (Apple was {apple_at_takeover:.0} RPM)")
        }
    }];
    for (name, state) in &s.decision.per_curve {
        out.push(match state {
            CurveState::Active(rpm) => format!("{name}: {rpm:.0} RPM"),
            CurveState::Inactive => format!("{name}: inactive (sensor not present)"),
            CurveState::Lost => format!("{name}: LOST (sensor stopped reading → max fan)"),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use siliconfan_core::metric::Unit;

    #[test]
    fn ctl_formats_units() {
        assert_eq!(format_value(47.373, Unit::Celsius), "47.4 °C");
        assert_eq!(format_value(4.243878, Unit::Watt), "4.24 W");
        assert_eq!(format_value(6654321.0 * 1024.0, Unit::Bytes), "6.35 GiB");
        assert_eq!(format_value(1198.0, Unit::Rpm), "1198 RPM");
        assert_eq!(format_value(2424.0, Unit::MHz), "2424 MHz");
        assert_eq!(format_value(50.0, Unit::Percent), "50 %");
        assert_eq!(format_value(2.548, Unit::Ampere), "2.55 A");
        assert_eq!(format_value(12.384, Unit::Volt), "12.38 V");
        assert_eq!(format_value(512.0 * 1024.0, Unit::Bytes), "512 KiB");
    }
}

#[cfg(test)]
mod status_tests {
    use super::*;
    use siliconfan_core::control::FanMode;
    use siliconfan_core::curve::{CurveState, TargetDecision};
    use siliconfan_core::ipc::FanStatus;

    #[test]
    fn ctl_status_formats_curves() {
        let base = |mode, decision| FanStatus {
            index: 0,
            mode,
            decision,
            apple_target: None,
            min: 1200.,
            max: 7200.,
            ramp_hold_s: None,
        };
        let s = base(
            FanMode::Manual { rpm: 4750., apple_at_takeover: 1200. },
            TargetDecision {
                rpm: 4750.,
                apple: 1200.,
                per_curve: vec![("cpu".into(), CurveState::Inactive), ("heatpipe".into(), CurveState::Active(4750.)), ("gpu".into(), CurveState::Lost)],
            },
        );
        let lines = format_fan_status(&s);
        assert_eq!(lines[0], "mode: controlling at 4750 RPM (Apple was 1200 RPM)");
        assert!(lines.contains(&"cpu: inactive (sensor not present)".to_string()), "{lines:?}");
        assert!(lines.contains(&"heatpipe: 4750 RPM".to_string()), "{lines:?}");
        assert!(lines.contains(&"gpu: LOST (sensor stopped reading → max fan)".to_string()), "{lines:?}");
        let apple = base(FanMode::Apple, TargetDecision { rpm: 1200., apple: 1200., per_curve: vec![] });
        assert_eq!(format_fan_status(&apple)[0], "mode: Apple in charge");
    }
}
