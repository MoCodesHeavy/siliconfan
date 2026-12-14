use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

/// A fan curve: input metric value (x) -> fan RPM (y).
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Curve {
    pub name: String,
    pub input: String,
    pub points: Vec<(f64, f64)>,
    pub enabled: bool,
}

impl Curve {
    /// Linear interpolation over points sorted by x; flat beyond both ends.
    pub fn eval(&self, x: f64) -> f64 {
        let mut pts = self.points.clone();
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (Some(first), Some(last)) = (pts.first(), pts.last()) else {
            return 0.0;
        };
        if x <= first.0 {
            return first.1;
        }
        if x >= last.0 {
            return last.1;
        }
        for w in pts.windows(2) {
            let ((x0, y0), (x1, y1)) = (w[0], w[1]);
            if x <= x1 {
                if x1 == x0 {
                    return y1;
                }
                return y0 + (y1 - y0) * (x - x0) / (x1 - x0);
            }
        }
        last.1
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case", tag = "state", content = "rpm")]
pub enum CurveState {
    /// Input present; the curve asks for this RPM.
    Active(f64),
    /// Input has never been seen (e.g. sensor absent on this machine); ignored.
    Inactive,
    /// Input was seen before but is missing now; forces max fan.
    Lost,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct TargetDecision {
    pub rpm: f64,
    /// The Apple value the curves were compared against.
    #[serde(default)]
    pub apple: f64,
    pub per_curve: Vec<(String, CurveState)>,
}

impl TargetDecision {
    /// The active curve asking for the most, if it asks for more than Apple.
    pub fn winner(&self) -> Option<&str> {
        self.per_curve
            .iter()
            .filter_map(|(n, s)| match s {
                CurveState::Active(r) if *r > self.apple => Some((n.as_str(), *r)),
                _ => None,
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(n, _)| n)
    }
}

/// Re-maps curve RPMs from one fan's range to another's (for Macs with two fans); a
/// zero-width source range leaves the curves unchanged.
pub fn scale_curves(curves: &[Curve], from: (f64, f64), to: (f64, f64)) -> Vec<Curve> {
    let width = from.1 - from.0;
    if width.abs() < f64::EPSILON || !width.is_finite() {
        return curves.to_vec();
    }
    let k = (to.1 - to.0) / width;
    curves
        .iter()
        .map(|c| Curve { points: c.points.iter().map(|(x, y)| (*x, to.0 + (y - from.0) * k)).collect(), ..c.clone() })
        .collect()
}

/// Target = clamp(max(apple_rpm, active curves), min, max); any lost input forces `max`.
/// Invalid limits (NaN, or min > max) never panic: the highest known value wins.
pub fn target_rpm(
    curves: &[Curve],
    latest: &HashMap<String, f64>,
    ever_seen: &HashSet<String>,
    apple_rpm: f64,
    min: f64,
    max: f64,
) -> TargetDecision {
    let mut rpm = apple_rpm;
    let mut lost = false;
    let mut per_curve = Vec::new();
    for c in curves.iter().filter(|c| c.enabled) {
        let state = match latest.get(&c.input) {
            Some(x) => CurveState::Active(c.eval(*x)),
            None if ever_seen.contains(&c.input) => CurveState::Lost,
            None => CurveState::Inactive,
        };
        match state {
            CurveState::Active(r) => rpm = rpm.max(r),
            CurveState::Lost => lost = true,
            CurveState::Inactive => {}
        }
        per_curve.push((c.name.clone(), state));
    }
    let limits_ok = min.is_finite() && max.is_finite() && min <= max;
    let rpm = match (lost, limits_ok) {
        (true, true) => max,
        (false, true) => rpm.clamp(min, max),
        // Bogus limits from the SMC: never panic, never go lower than anything we know.
        (_, false) => rpm.max(min).max(max),
    };
    TargetDecision { rpm, apple: apple_rpm, per_curve }
}

/// Rises immediately; falls only after demand stays lower for `down_delay_s` seconds.
#[derive(Debug, Clone)]
pub struct Ramp {
    down_delay_s: u64,
    output: Option<f64>,
    below_since: Option<u64>,
}

impl Ramp {
    pub fn new(down_delay_s: u64) -> Ramp {
        Ramp { down_delay_s, output: None, below_since: None }
    }

    /// Seconds until a pending ramp-down applies; `None` when not holding.
    pub fn hold_remaining(&self, now: u64) -> Option<u64> {
        self.below_since.map(|since| self.down_delay_s.saturating_sub(now.saturating_sub(since)))
    }

    pub fn step(&mut self, now: u64, desired: f64) -> f64 {
        match self.output {
            Some(out) if desired < out => {
                let since = *self.below_since.get_or_insert(now);
                if now.saturating_sub(since) >= self.down_delay_s {
                    self.output = Some(desired);
                    self.below_since = None;
                }
            }
            _ => {
                self.output = Some(desired);
                self.below_since = None;
            }
        }
        self.output.unwrap_or(desired)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cpu() -> Curve {
        Curve {
            name: "cpu".into(),
            input: "cpu.die.max".into(),
            points: vec![(50., 1200.), (60., 2500.), (70., 4000.), (80., 5500.), (88., 7199.)],
            enabled: true,
        }
    }

    #[test]
    fn eval_interpolates_and_clamps_ends() {
        let c = cpu();
        assert_eq!(c.eval(40.), 1200.);
        assert_eq!(c.eval(55.), 1850.);
        assert_eq!(c.eval(95.), 7199.);
    }

    #[test]
    fn eval_sorts_unsorted_points() {
        let mut c = cpu();
        c.points.reverse();
        assert_eq!(c.eval(55.), 1850.);
    }

    #[test]
    fn target_is_max_of_curves_and_apple() {
        let latest = HashMap::from([("cpu.die.max".to_string(), 65.)]);
        let seen = HashSet::from(["cpu.die.max".to_string()]);
        assert_eq!(target_rpm(&[cpu()], &latest, &seen, 1200., 1199., 7199.).rpm, 3250.);
        assert_eq!(target_rpm(&[cpu()], &latest, &seen, 5000., 1199., 7199.).rpm, 5000.);
    }

    #[test]
    fn disabled_curves_are_omitted() {
        let mut c = cpu();
        c.enabled = false;
        let latest = HashMap::from([("cpu.die.max".to_string(), 85.)]);
        let seen = HashSet::from(["cpu.die.max".to_string()]);
        let d = target_rpm(&[c], &latest, &seen, 1200., 1199., 7199.);
        assert_eq!(d.rpm, 1200.);
        assert!(d.per_curve.is_empty());
    }

    #[test]
    fn never_seen_input_is_inactive() {
        let d = target_rpm(&[cpu()], &HashMap::new(), &HashSet::new(), 1200., 1199., 7199.);
        assert_eq!(d.rpm, 1200.);
        assert!(matches!(d.per_curve[0].1, CurveState::Inactive));
    }

    #[test]
    fn lost_input_forces_max() {
        let seen = HashSet::from(["cpu.die.max".to_string()]);
        let d = target_rpm(&[cpu()], &HashMap::new(), &seen, 1200., 1199., 7199.);
        assert_eq!(d.rpm, 7199.);
        assert!(matches!(d.per_curve[0].1, CurveState::Lost));
    }

    #[test]
    fn invalid_limits_do_not_panic_and_stay_high() {
        let latest = HashMap::from([("cpu.die.max".to_string(), 65.)]);
        let seen = HashSet::from(["cpu.die.max".to_string()]);
        let d = target_rpm(&[cpu()], &latest, &seen, 1200., 1199., 0.);
        assert!(d.rpm >= 3250., "{}", d.rpm);
        let d = target_rpm(&[cpu()], &latest, &seen, 1200., f64::NAN, f64::NAN);
        assert!(d.rpm >= 3250., "{}", d.rpm);
    }

    #[test]
    fn ramp_rises_now_falls_after_delay() {
        let mut r = Ramp::new(10);
        assert_eq!(r.step(0, 4000.), 4000.);
        assert_eq!(r.step(5, 2000.), 4000.);
        assert_eq!(r.step(14, 2000.), 4000.);
        assert_eq!(r.step(15, 2000.), 2000.);
        assert_eq!(r.step(16, 3000.), 3000.);
    }

    #[test]
    fn ramp_delay_resets_if_demand_rises_again() {
        let mut r = Ramp::new(10);
        assert_eq!(r.step(0, 4000.), 4000.);
        assert_eq!(r.step(5, 2000.), 4000.);
        assert_eq!(r.step(8, 4500.), 4500.);
        assert_eq!(r.step(9, 2000.), 4500.);
        assert_eq!(r.step(18, 2000.), 4500.);
        assert_eq!(r.step(19, 2000.), 2000.);
    }

    #[test]
    fn hold_remaining_counts_down() {
        let mut r = Ramp::new(10);
        r.step(90, 3000.);
        assert_eq!(r.hold_remaining(95), None);
        r.step(100, 1200.);
        assert_eq!(r.hold_remaining(104), Some(6));
        r.step(110, 1200.);
        assert_eq!(r.hold_remaining(111), None);
    }

    #[test]
    fn winner_is_highest_active() {
        let d = TargetDecision {
            rpm: 3000.,
            apple: 1200.,
            per_curve: vec![("a".into(), CurveState::Active(2000.)), ("b".into(), CurveState::Active(3000.)), ("c".into(), CurveState::Inactive)],
        };
        assert_eq!(d.winner(), Some("b"));
        let d = TargetDecision { rpm: 1200., apple: 1200., per_curve: vec![("a".into(), CurveState::Active(1000.))] };
        assert_eq!(d.winner(), None);
    }

    #[test]
    fn scale_curves_maps_range() {
        let c = vec![Curve { name: "a".into(), input: "x".into(), points: vec![(1., 4200.), (2., 7200.)], enabled: true }];
        let s = scale_curves(&c, (1200., 7200.), (1000., 5000.));
        assert_eq!(s[0].points, vec![(1., 3000.), (2., 5000.)]);
        assert_eq!(scale_curves(&c, (1200., 1200.), (1000., 5000.)), c);
    }
}
