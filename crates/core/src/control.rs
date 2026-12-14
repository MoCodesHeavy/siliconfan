//! Decides each tick whether Apple's SMC or our curves drive the fan.
//!
//! Auto: Apple has full control. Custom (owner ruling 2026-12-04): SiliconFan holds the fan on
//! the curves the whole time, never below the fan's minimum (so it never stops), with no
//! periodic hand-back to Apple. Safety that stays: a lost sensor sends the fan to maximum, and
//! Apple gets the fan back when there is nothing to drive it with (no active curve), on bad
//! fan limits, or when the service stops.
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::config::{Config, Mode};
use crate::curve::{target_rpm, CurveState, Ramp, TargetDecision};

/// What the fan hardware reports this tick. `target` is Apple's target while Apple is in charge.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct FanReading {
    pub target: f64,
    pub min: f64,
    pub max: f64,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum FanMode {
    Apple,
    Manual { rpm: f64, apple_at_takeover: f64 },
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action {
    None,
    SetManual(f64),
    ReturnToApple,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
pub struct ControllerView {
    pub ramp_hold_s: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct Controller {
    pub mode: FanMode,
    ramp: Ramp,
    down_delay_s: u64,
}

fn limits_ok(f: &FanReading) -> bool {
    f.min.is_finite() && f.max.is_finite() && f.min <= f.max
}

impl Controller {
    pub fn new(down_delay_s: u64) -> Controller {
        Controller { mode: FanMode::Apple, ramp: Ramp::new(down_delay_s), down_delay_s }
    }

    /// After a failed fan write: assume Apple is (or will be made) in charge.
    pub fn forget_manual(&mut self) {
        self.mode = FanMode::Apple;
        // Replaced with the configured delay at the next take-over.
        self.ramp = Ramp::new(self.down_delay_s);
    }

    fn hand_back(&mut self) -> Action {
        let was_manual = matches!(self.mode, FanMode::Manual { .. });
        self.forget_manual();
        if was_manual {
            Action::ReturnToApple
        } else {
            Action::None
        }
    }

    /// Live controller state for the UI's "why" line.
    pub fn view(&self, now: u64) -> ControllerView {
        let manual = matches!(self.mode, FanMode::Manual { .. });
        ControllerView { ramp_hold_s: if manual { self.ramp.hold_remaining(now) } else { None } }
    }

    pub fn step(
        &mut self,
        now: u64,
        cfg: &Config,
        latest: &HashMap<String, f64>,
        ever_seen: &HashSet<String>,
        fan: FanReading,
    ) -> (Action, TargetDecision) {
        let empty = TargetDecision { rpm: fan.target, apple: fan.target, per_curve: Vec::new() };
        if cfg.mode == Mode::Auto || !limits_ok(&fan) {
            return (self.hand_back(), empty);
        }
        // Apple's own demand isn't part of Custom: curves alone, floored at the fan minimum.
        let d = target_rpm(&cfg.curves, latest, ever_seen, 0.0, fan.min, fan.max);
        let lost = d.per_curve.iter().any(|(_, s)| *s == CurveState::Lost);
        let active = d.per_curve.iter().any(|(_, s)| matches!(s, CurveState::Active(_)));
        if !lost && !active {
            return (self.hand_back(), d);
        }
        match self.mode {
            FanMode::Apple => {
                if !fan.target.is_finite() {
                    return (Action::None, d);
                }
                self.ramp = Ramp::new(cfg.down_delay_s);
                // Start from Apple's current speed so switching under load ramps down gently.
                let rpm = if lost { fan.max } else { self.ramp.step(now, d.rpm.max(fan.target.min(fan.max))) };
                self.mode = FanMode::Manual { rpm, apple_at_takeover: fan.target };
                (Action::SetManual(rpm), d)
            }
            FanMode::Manual { rpm, apple_at_takeover } => {
                let out = if lost {
                    self.ramp = Ramp::new(cfg.down_delay_s);
                    self.ramp.step(now, fan.max)
                } else {
                    self.ramp.step(now, d.rpm)
                };
                if (out - rpm).abs() >= cfg.rewrite_threshold_rpm || (lost && out != rpm) {
                    self.mode = FanMode::Manual { rpm: out, apple_at_takeover };
                    return (Action::SetManual(out), d);
                }
                (Action::None, d)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, Mode};
    use std::collections::{HashMap, HashSet};

    const HP: &str = "hwmon.macsmc_hwmon.heatpipe-power";

    fn custom() -> Config {
        Config { mode: Mode::Custom, ..Default::default() }
    }
    fn auto() -> Config {
        Config::default()
    }
    fn fan(t: f64) -> FanReading {
        FanReading { target: t, min: 1199., max: 7199. }
    }
    fn hp(w: f64) -> (HashMap<String, f64>, HashSet<String>) {
        (HashMap::from([(HP.to_string(), w)]), HashSet::from([HP.to_string()]))
    }
    fn step(c: &mut Controller, now: u64, cfg: &Config, w: f64, f: FanReading) -> Action {
        let (l, s) = hp(w);
        c.step(now, cfg, &l, &s, f).0
    }

    #[test]
    fn auto_mode_never_writes() {
        let mut c = Controller::new(10);
        assert_eq!(step(&mut c, 0, &auto(), 25., fan(1200.)), Action::None);
        assert_eq!(c.mode, FanMode::Apple);
    }

    #[test]
    fn auto_mode_returns_to_apple_from_manual() {
        let mut c = Controller::new(10);
        assert_eq!(step(&mut c, 0, &custom(), 20., fan(1200.)), Action::SetManual(4500.));
        assert_eq!(step(&mut c, 1, &auto(), 20., fan(4500.)), Action::ReturnToApple);
        assert_eq!(c.mode, FanMode::Apple);
    }

    #[test]
    fn custom_takes_over_at_once() {
        let mut c = Controller::new(10);
        assert_eq!(step(&mut c, 0, &custom(), 20., fan(1200.)), Action::SetManual(4500.));
        assert_eq!(c.mode, FanMode::Manual { rpm: 4500., apple_at_takeover: 1200. });
    }

    /// Owner ruling 2026-12-04: Custom holds the fan; Apple turning it off at idle no longer wins.
    #[test]
    fn custom_holds_at_fan_minimum_when_cool() {
        let mut c = Controller::new(10);
        // The heatpipe curve's floor is 1200 (never below the fan's 1199 minimum).
        assert_eq!(step(&mut c, 0, &custom(), 3., fan(0.)), Action::SetManual(1200.));
        for t in 1..600 {
            assert_eq!(step(&mut c, t, &custom(), 3., fan(1200.)), Action::None, "t={t}");
        }
        assert_eq!(c.mode, FanMode::Manual { rpm: 1200., apple_at_takeover: 0. });
    }

    #[test]
    fn custom_never_hands_back_or_probes_after_load() {
        let mut c = Controller::new(10);
        assert_eq!(step(&mut c, 0, &custom(), 20., fan(0.)), Action::SetManual(4500.));
        // Lower demand from t=1; the 10 s ramp-down delay ends at t=11.
        for t in 1..11 {
            assert_eq!(step(&mut c, t, &custom(), 3., fan(4500.)), Action::None, "t={t}");
        }
        assert_eq!(step(&mut c, 11, &custom(), 3., fan(4500.)), Action::SetManual(1200.));
        for t in 12..300 {
            assert_eq!(step(&mut c, t, &custom(), 3., fan(1200.)), Action::None, "t={t}");
        }
    }

    #[test]
    fn switching_to_custom_under_load_ramps_down_from_apples_speed() {
        let mut c = Controller::new(10);
        assert_eq!(step(&mut c, 0, &custom(), 16., fan(5000.)), Action::SetManual(5000.));
        for t in 1..11 {
            assert_eq!(step(&mut c, t, &custom(), 16., fan(5000.)), Action::None, "t={t}");
        }
        assert_eq!(step(&mut c, 11, &custom(), 16., fan(5000.)), Action::SetManual(3300.));
    }

    #[test]
    fn ramps_up_immediately_while_manual() {
        let mut c = Controller::new(10);
        step(&mut c, 0, &custom(), 20., fan(1200.));
        assert_eq!(step(&mut c, 1, &custom(), 25., fan(4500.)), Action::SetManual(6000.));
    }

    #[test]
    fn lost_input_goes_max_immediately() {
        let mut c = Controller::new(10);
        step(&mut c, 0, &custom(), 20., fan(1200.));
        let seen = HashSet::from([HP.to_string()]);
        let (a, _) = c.step(1, &custom(), &HashMap::new(), &seen, fan(4500.));
        assert_eq!(a, Action::SetManual(7199.));
    }

    #[test]
    fn lost_input_takes_over_from_apple() {
        let mut c = Controller::new(10);
        let seen = HashSet::from([HP.to_string()]);
        let (a, _) = c.step(0, &custom(), &HashMap::new(), &seen, fan(1200.));
        assert_eq!(a, Action::SetManual(7199.));
    }

    #[test]
    fn invalid_limits_return_to_apple() {
        let mut c = Controller::new(10);
        step(&mut c, 0, &custom(), 20., fan(1200.));
        let bad = FanReading { target: 4500., min: 1199., max: 0. };
        assert_eq!(step(&mut c, 1, &custom(), 20., bad), Action::ReturnToApple);
        let nan = FanReading { target: f64::NAN, min: f64::NAN, max: f64::NAN };
        assert_eq!(step(&mut c, 2, &custom(), 20., nan), Action::None);
    }

    #[test]
    fn tiny_changes_do_not_rewrite() {
        let mut c = Controller::new(10);
        step(&mut c, 0, &custom(), 20., fan(1200.));
        assert_eq!(step(&mut c, 1, &custom(), 20.1, fan(4500.)), Action::None); // curve 4530
    }

    #[test]
    fn forget_manual_resets_to_apple() {
        let mut c = Controller::new(10);
        step(&mut c, 0, &custom(), 20., fan(1200.));
        c.forget_manual();
        assert_eq!(c.mode, FanMode::Apple);
    }

    /// Nothing to drive the fan with (every input unknown): Apple keeps it.
    #[test]
    fn unknown_input_never_takes_over() {
        let mut c = Controller::new(10);
        let mut cfg = custom();
        cfg.curves = vec![crate::curve::Curve { name: "typo".into(), input: "does.not.exist".into(), points: vec![(0., 7000.)], enabled: true }];
        for t in 0..10 {
            let (a, d) = c.step(t, &cfg, &HashMap::new(), &HashSet::new(), fan(1200.));
            assert_eq!(a, Action::None);
            assert_eq!(d.per_curve, vec![("typo".to_string(), CurveState::Inactive)]);
        }
    }

    #[test]
    fn hands_back_when_no_curve_is_active() {
        let mut c = Controller::new(10);
        step(&mut c, 0, &custom(), 20., fan(1200.));
        let cfg = Config { curves: vec![], ..custom() };
        let (a, _) = c.step(1, &cfg, &HashMap::new(), &HashSet::new(), fan(4500.));
        assert_eq!(a, Action::ReturnToApple);
    }

    #[test]
    fn view_ramp_hold() {
        let mut c = Controller::new(10);
        let cfg = custom();
        assert_eq!(c.view(0), ControllerView { ramp_hold_s: None });
        step(&mut c, 0, &cfg, 20., fan(1200.));
        step(&mut c, 1, &cfg, 3., fan(4500.));
        assert_eq!(c.view(4).ramp_hold_s, Some(7));
    }
}
