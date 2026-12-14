//! Built-in names for SMC keys, only where measured on the chip itself.

/// CPU die sensors on M2 (t8112): all 27 `Tp…` keys rose 20–35 °C under performance-core load
/// and not under efficiency-core or GPU load (load tests on a j493, 2026-12-04).
const T8112_CPU_DIE: [&str; 27] = [
    "Tp00", "Tp01", "Tp02", "Tp04", "Tp05", "Tp06", "Tp08", "Tp09", "Tp0A", "Tp0C", "Tp0D", "Tp0E", "Tp0a", "Tp0b",
    "Tp0c", "Tp0e", "Tp0f", "Tp0g", "Tp0i", "Tp0j", "Tp0k", "Tp0m", "Tp0n", "Tp0o", "Tp0q", "Tp0r", "Tp0s",
];

/// GPU die sensors on M2 (t8112): with 4× vkcube on the GPU (~2 W on PP1b) all six rose ~10 °C;
/// with 8 busy CPU threads (~10 W) they rose ~4 °C, by heat spread (j493, 2026-12-04).
/// macOS 27.3, Metal compute kernel for 20 s (2026-12-05): 31–36 → 37–50 °C, PP1b 0 → 4.9–5.0 W,
/// gpu.freq up to 1398 MHz (powermetrics' max too). They did not drop to ~4.6 °C there: at idle
/// the GPU still ran 0–18 % with the display on (31–36 °C).
const T8112_GPU_DIE: [&str; 6] = ["Tg0e", "Tg0f", "Tg0m", "Tg0n", "Tg0q", "Tg0r"];

/// Other measured names on M2 (t8112), same tests:
/// - PP0b: 2→12 W with 4 performance cores busy, unchanged with efficiency cores busy.
/// - PPbb: 0.4→2 W with 4 efficiency cores busy, unchanged with performance cores busy.
/// - PP1b: 0 W at idle and under CPU load, ~1.2–2.3 W only under GPU load; on macOS 4.98 W
///   under a Metal kernel vs powermetrics' GPU 7.50 W, 0.00 W under CPU and ANE loads (2026-12-05).
/// - No ANE power key: on macOS (2026-12-05), with Vision on the Neural Engine (powermetrics' ANE
///   0 → 1.72 W) no P*** key followed it alone. PP0b rose 1.06 → 1.79 W (r = 0.90 against
///   powermetrics' ANE power) and stayed at 1.05 W with the same Vision work on the CPU only; it
///   also rises 1.0 → 4.5 W with the P cores busy, so it is a rail shared by both.
/// - TB1T: equals the battery driver's own temperature; TB2T is its sibling (Asahi's device
///   tree names TB0T "Battery Hotspot", so TB… is the battery).
const T8112_NAMED: [(&str, &str); 5] = [
    ("PP0b", "CPU power (P-cores + Neural Engine)"),
    ("PPbb", "CPU power (efficiency cores)"),
    ("PP1b", "GPU power"),
    ("TB1T", "Battery temperature 1"),
    ("TB2T", "Battery temperature 2"),
];

/// A measured name for `key` on this SoC, or None (the app hides keys without a name; Identify
/// sensors can still name them from measurements on the owner's Mac).
pub fn known_label(soc: Option<&str>, key: &str) -> Option<String> {
    if soc != Some("t8112") {
        return None;
    }
    if let Some(i) = T8112_CPU_DIE.iter().position(|k| *k == key) {
        return Some(format!("CPU die sensor {}", i + 1));
    }
    if let Some(i) = T8112_GPU_DIE.iter().position(|k| *k == key) {
        return Some(format!("GPU die {}", i + 1));
    }
    T8112_NAMED.iter().find(|(k, _)| *k == key).map(|(_, l)| l.to_string())
}

/// Below this, a reading from `key` means the sensor is asleep, not a temperature: the GPU die
/// sensors on M2 read ~4.6 °C while the GPU is power-gated (seen on a j493, 2026-12-04/05).
pub fn asleep_below(soc: Option<&str>, key: &str) -> Option<f64> {
    (soc == Some("t8112") && T8112_GPU_DIE.contains(&key)).then_some(10.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measured_m2_names() {
        let m2 = Some("t8112");
        assert_eq!(known_label(m2, "Tp00").as_deref(), Some("CPU die sensor 1"));
        assert_eq!(known_label(m2, "Tp0s").as_deref(), Some("CPU die sensor 27"));
        assert_eq!(known_label(m2, "PP0b").as_deref(), Some("CPU power (P-cores + Neural Engine)"));
        assert_eq!(known_label(m2, "PPbb").as_deref(), Some("CPU power (efficiency cores)"));
        assert_eq!(known_label(m2, "PP1b").as_deref(), Some("GPU power"));
        assert_eq!(known_label(m2, "TB1T").as_deref(), Some("Battery temperature 1"));
    }

    #[test]
    fn gpu_die_asleep_floor() {
        assert_eq!(asleep_below(Some("t8112"), "Tg0e"), Some(10.0));
        assert_eq!(asleep_below(Some("t8112"), "Tp01"), None);
        assert_eq!(asleep_below(Some("t8103"), "Tg0e"), None);
    }

    #[test]
    fn t8112_gpu_die_names() {
        assert_eq!(known_label(Some("t8112"), "Tg0e").as_deref(), Some("GPU die 1"));
        assert_eq!(known_label(Some("t8112"), "Tg0r").as_deref(), Some("GPU die 6"));
        assert_eq!(known_label(Some("t8103"), "Tg0e"), None);
    }

    /// The Stats "m2Gen" table didn't match a real j493 (no Tp1h/Tg0j): none of these get a
    /// name by table.
    #[test]
    fn unmeasured_keys_stay_unnamed() {
        for key in ["Tp1h", "Tg0j", "TCMz", "PPMR", "Vb0f"] {
            assert_eq!(known_label(Some("t8112"), key), None, "{key}");
        }
    }

    #[test]
    fn names_only_on_the_measured_chip() {
        assert_eq!(known_label(Some("t6020"), "Tp01"), None);
        assert_eq!(known_label(None, "Tp01"), None);
    }
}
