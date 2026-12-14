use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::curve::Curve;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Apple's SMC controls the fan.
    Auto,
    /// Our curves control the fan (never below Apple's choice).
    Custom,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Config {
    pub mode: Mode,
    pub poll_ms: u64,
    pub down_delay_s: u64,
    pub history_len: usize,
    pub curves: Vec<Curve>,
    /// While in manual, don't rewrite the target for smaller changes than this.
    pub rewrite_threshold_rpm: f64,
    /// Names the owner confirmed for SMC keys (key → label), e.g. from Identify sensors.
    pub sensor_names: BTreeMap<String, SensorName>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct SensorName {
    pub label: String,
}

impl Default for Config {
    fn default() -> Config {
        let die = vec![(50., 1200.), (60., 2500.), (70., 4000.), (80., 5500.), (88., 7199.)];
        let curve = |name: &str, input: &str, points: Vec<(f64, f64)>| Curve {
            name: name.into(),
            input: input.into(),
            points,
            enabled: true,
        };
        Config {
            mode: Mode::Auto,
            poll_ms: 1000,
            down_delay_s: 10,
            history_len: 3600,
            rewrite_threshold_rpm: 50.0,
            sensor_names: BTreeMap::new(),
            curves: vec![
                curve("cpu", "cpu.die.max", die.clone()),
                curve("gpu", "gpu.die.max", die),
                curve(
                    "heatpipe",
                    "hwmon.macsmc_hwmon.heatpipe-power",
                    // Starts above idle spikes (3–9 W seen on j493) so the fan doesn't cycle.
                    vec![(8., 1200.), (15., 3000.), (20., 4500.), (25., 6000.)],
                ),
                // Fallback when no die temps are exposed (spec).
                curve("cpu-load", "cpu.load.total", vec![(50., 1200.), (100., 3000.)]),
            ],
        }
    }
}

impl Config {
    /// Rejects values the daemon must never act on: non-finite or empty curves, zero poll.
    pub fn validate(&self) -> Result<(), String> {
        // Bounded so the systemd watchdog (10 s) is always fed and CPU load stays measurable.
        if !(100..=5000).contains(&self.poll_ms) {
            return Err("poll_ms must be between 100 and 5000".into());
        }
        if self.down_delay_s > 120 {
            return Err("down_delay_s must be between 0 and 120".into());
        }
        if !(10.0..=500.0).contains(&self.rewrite_threshold_rpm) {
            return Err("rewrite_threshold_rpm must be between 10 and 500".into());
        }
        for (key, n) in &self.sensor_names {
            if key.len() != 4 || !key.bytes().all(|b| b.is_ascii_graphic()) {
                return Err(format!("sensor name key '{key}' must be 4 printable characters"));
            }
            let len = n.label.trim().chars().count();
            if !(1..=64).contains(&len) {
                return Err(format!("sensor name for '{key}' must be 1-64 characters"));
            }
        }
        let mut names = std::collections::HashSet::new();
        for c in &self.curves {
            let n = c.name.trim();
            if n.is_empty() {
                return Err("every curve needs a name".into());
            }
            if !names.insert(n) {
                return Err(format!("curve names must be unique ('{n}' appears twice)"));
            }
        }
        if self.history_len == 0 {
            return Err("history_len must be > 0".into());
        }
        for c in &self.curves {
            if c.points.is_empty() {
                return Err(format!("curve '{}' has no points", c.name));
            }
            if c.points.iter().any(|(x, y)| !x.is_finite() || !y.is_finite()) {
                return Err(format!("curve '{}' has a non-finite point", c.name));
            }
        }
        Ok(())
    }
}

/// Load config; on a missing or unparseable file return defaults (mode Auto) and a warning.
pub fn load(path: &Path) -> (Config, Option<String>) {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            return (
                Config::default(),
                Some(format!("config {} not read ({e}); using defaults", path.display())),
            )
        }
    };
    match toml::from_str::<Config>(&text).map_err(|e| e.to_string()).and_then(|c| c.validate().map(|_| c)) {
        Ok(c) => (c, None),
        Err(e) => (
            Config::default(),
            Some(format!("config {} invalid ({e}); using defaults", path.display())),
        ),
    }
}

/// Atomically write config (temp file + rename), creating the parent dir.
pub fn save(path: &Path, cfg: &Config) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = toml::to_string_pretty(cfg).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_spec() {
        let c = Config::default();
        assert_eq!(c.mode, Mode::Auto);
        assert_eq!(c.poll_ms, 1000);
        assert_eq!(c.down_delay_s, 10);
        assert_eq!(c.history_len, 3600);
        let inputs: Vec<&str> = c.curves.iter().map(|c| c.input.as_str()).collect();
        assert_eq!(inputs, ["cpu.die.max", "gpu.die.max", "hwmon.macsmc_hwmon.heatpipe-power", "cpu.load.total"]);
        let die = vec![(50., 1200.), (60., 2500.), (70., 4000.), (80., 5500.), (88., 7199.)];
        assert_eq!(c.curves[0].points, die);
        assert_eq!(c.curves[1].points, die);
        assert_eq!(c.curves[2].points, vec![(8., 1200.), (15., 3000.), (20., 4500.), (25., 6000.)]);
        assert_eq!(c.curves[3].points, vec![(50., 1200.), (100., 3000.)]);
        assert!(c.curves.iter().all(|c| c.enabled));
    }

    #[test]
    fn missing_file_gives_defaults_with_warning() {
        let dir = tempfile::tempdir().unwrap();
        let (c, w) = load(&dir.path().join("nope.toml"));
        assert_eq!(c, Config::default());
        assert!(w.is_some());
    }

    #[test]
    fn corrupt_file_falls_back_to_auto_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("c.toml");
        std::fs::write(&p, "mode = 'custom'\ncurves = 7").unwrap();
        let (c, w) = load(&p);
        assert_eq!(c.mode, Mode::Auto);
        assert_eq!(c, Config::default());
        assert!(w.is_some());
    }

    #[test]
    fn partial_file_keeps_given_fields_and_defaults_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("c.toml");
        std::fs::write(&p, "mode = 'custom'\npoll_ms = 500\n").unwrap();
        let (c, w) = load(&p);
        assert!(w.is_none(), "{w:?}");
        assert_eq!(c.mode, Mode::Custom);
        assert_eq!(c.poll_ms, 500);
        assert_eq!(c.curves, Config::default().curves);
    }

    #[test]
    fn nan_curve_point_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("c.toml");
        let mut c = Config { mode: Mode::Custom, ..Default::default() };
        c.curves[0].points[1] = (f64::NAN, 2500.);
        assert!(c.validate().is_err());
        std::fs::write(&p, toml::to_string(&c).unwrap()).unwrap();
        let (back, w) = load(&p);
        assert_eq!(back, Config::default());
        assert!(w.is_some());
    }

    #[test]
    fn empty_curve_and_zero_poll_are_rejected() {
        let mut c = Config::default();
        c.curves[0].points.clear();
        assert!(c.validate().is_err());
        assert!(Config { poll_ms: 0, ..Default::default() }.validate().is_err());
        assert!(Config { poll_ms: 99, ..Default::default() }.validate().is_err());
        assert!(Config { poll_ms: 5001, ..Default::default() }.validate().is_err());
        assert!(Config { poll_ms: 100, ..Default::default() }.validate().is_ok());
        assert!(Config { poll_ms: 5000, ..Default::default() }.validate().is_ok());
        assert!(Config::default().validate().is_ok());
    }

    #[test]
    fn old_config_without_tunables_keeps_curves() {
        let toml = "mode = \"custom\"\n[[curves]]\nname = \"mine\"\ninput = \"x\"\npoints = [[1.0, 2000.0]]\nenabled = true\n";
        let c: Config = toml::from_str(toml).unwrap();
        assert_eq!(c.rewrite_threshold_rpm, 50.0);
        assert_eq!(c.curves.len(), 1);
        assert_eq!(c.curves[0].name, "mine");
        assert_eq!(c.mode, Mode::Custom);
    }

    /// Configs saved before Custom held the fan still load (the Apple-check settings are ignored).
    #[test]
    fn old_config_with_removed_apple_check_settings_loads() {
        let toml = "mode = \"custom\"\ntakeover_margin_rpm = 200.0\ntakeover_ticks = 3\nprobe_interval_s = 60\n";
        let c: Config = toml::from_str(toml).unwrap();
        assert_eq!(c.mode, Mode::Custom);
        assert!(c.validate().is_ok());
    }

    #[test]
    fn ranges() {
        let bad = |f: fn(&mut Config), field: &str| {
            let mut c = Config::default();
            f(&mut c);
            let e = c.validate().unwrap_err();
            assert!(e.contains(field), "{e}");
        };
        bad(|c| c.down_delay_s = 121, "down_delay_s");
        bad(|c| c.rewrite_threshold_rpm = 5.0, "rewrite_threshold_rpm");
        assert_eq!(Config::default().validate(), Ok(()));
    }

    #[test]
    fn duplicate_or_blank_curve_names_rejected() {
        let mut c = Config::default();
        c.curves[1].name = c.curves[0].name.clone();
        assert!(c.validate().unwrap_err().contains("unique"));
        let mut c = Config::default();
        c.curves[0].name = "  ".into();
        assert!(c.validate().unwrap_err().contains("name"));
    }

    #[test]
    fn sensor_names_roundtrip_and_validate() {
        let c: Config = toml::from_str("[sensor_names.Tp0Y]\nlabel = \"CPU Power\"\n").unwrap();
        assert_eq!(c.sensor_names["Tp0Y"].label, "CPU Power");
        assert_eq!(c.validate(), Ok(()));
        let mut bad = Config::default();
        bad.sensor_names.insert("Tp0YY".into(), SensorName { label: "x".into() });
        assert!(bad.validate().unwrap_err().contains("Tp0YY"));
        let mut empty = Config::default();
        empty.sensor_names.insert("Tp0Y".into(), SensorName { label: "  ".into() });
        assert!(empty.validate().unwrap_err().contains("Tp0Y"));
    }

    #[test]
    fn save_then_load_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub/c.toml");
        let mut c = Config { mode: Mode::Custom, ..Default::default() };
        c.curves[0].points[0] = (45., 1500.);
        save(&p, &c).unwrap();
        let (back, w) = load(&p);
        assert_eq!(back, c);
        assert!(w.is_none());
    }
}
