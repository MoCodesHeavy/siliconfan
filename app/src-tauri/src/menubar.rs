//! The macOS menu-bar item (option B): a coloured level bar before each value,
//! "▎47° ▎3 980 rpm ▎6.4 W" by default, with any sensor addable (Settings → Menu bar).
//! Pure Rust (text and an RGBA image), so it is tested on Linux; only the tray calls that show
//! it are macOS-only.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))] // drawn only in the macOS menu bar

use siliconfan_core::metric::{Group, MetricInfo, Sample, Unit};
use siliconfan_core::snapshot::Snapshot;

use crate::tray::group;

/// One bar: 4 pt × 15 pt at 2×, 2 pt corner radius.
pub const BAR_W: u32 = 8;
pub const BAR_H: u32 = 30;
const RADIUS: i64 = 4;
/// A present value always shows at least this many pixels (the widget's `min-height`).
const MIN_FILL: u32 = 2;

const TEAL: [u8; 3] = [0x40, 0xe0, 0xc4];
const YELLOW: [u8; 3] = [0xff, 0xd0, 0x60];
/// The app's temperature green (`--tmp`) and warning orange (`--mark`).
const GREEN: [u8; 3] = [0x6f, 0xe0, 0x8a];
const ORANGE: [u8; 3] = [0xff, 0x9f, 0x43];
const RED: [u8; 3] = [0xff, 0x5a, 0x5a];
/// Scales: temperature 0–100 °C, power 0–30 W (the KDE widget's).
const TEMP_FULL: f64 = 100.0;
const POWER_FULL: f64 = 30.0;

/// The fan's full scale when the daemon reports no max (this Mac's, j493).
const FAN_FULL: f64 = 7199.0;

/// A reading worth showing: NaN or ±inf counts as none ("–", track only), never "NaN°".
fn fin(v: Option<f64>) -> Option<f64> {
    v.filter(|x| x.is_finite())
}

fn temp_of(s: &Snapshot) -> Option<f64> {
    fin(s.cpu_die).or(fin(s.temp_max))
}

fn fan_full(s: &Snapshot) -> f64 {
    fin(s.fan_max).filter(|m| *m > 0.0).unwrap_or(FAN_FULL)
}

pub struct BarsImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// `[temperature, fan, power]`, the order of the title's numbers, as (fill 0..=1, colour);
/// `None` = no reading (track only). Each bar has its own colour (the app's for that sensor).
fn levels(s: &Snapshot) -> [Option<(f64, [u8; 3])>; 3] {
    let temp = temp_of(s).map(|t| (t / TEMP_FULL, temp_colour(t)));
    // No max reported: the usual full scale, not an empty bar that reads as "fan almost off".
    let fan = fin(s.fan_rpm).map(|r| (r / fan_full(s), TEAL));
    let power = fin(s.power_system).map(|w| (w / POWER_FULL, YELLOW));
    [temp, fan, power]
}

fn temp_colour(t: f64) -> [u8; 3] {
    if t >= 80.0 {
        RED
    } else if t >= 60.0 {
        ORANGE
    } else {
        GREEN
    }
}

/// Inside a `BAR_W × BAR_H` rounded rectangle (local coordinates)?
fn in_rounded(x: u32, y: u32) -> bool {
    let (x, y, w, h) = (x as i64, y as i64, BAR_W as i64, BAR_H as i64);
    let cx = if x < RADIUS { RADIUS } else if x >= w - RADIUS { w - RADIUS - 1 } else { return true };
    let cy = if y < RADIUS { RADIUS } else if y >= h - RADIUS { h - RADIUS - 1 } else { return true };
    let (dx, dy) = (2 * (x - cx) + 1, 2 * (y - cy) + 1); // half-pixel centres, doubled
    dx * dx + dy * dy <= (2 * RADIUS) * (2 * RADIUS)
}

/// Draws one bar (track plus fill from the bottom) at `(x0, top)` into an RGBA buffer `w` wide.
fn draw_bar(rgba: &mut [u8], w: u32, x0: u32, top: u32, level: Option<(f64, [u8; 3])>, dark_menu_bar: bool) {
    let track: [u8; 4] = if dark_menu_bar { [255, 255, 255, 51] } else { [0, 0, 0, 41] };
    let fill_px = level.map(|(f, _)| ((f.clamp(0.0, 1.0) * BAR_H as f64).round() as u32).max(MIN_FILL)).unwrap_or(0);
    for y in 0..BAR_H {
        for x in 0..BAR_W {
            if !in_rounded(x, y) {
                continue;
            }
            let c = match level {
                Some((_, rgb)) if y >= BAR_H - fill_px => [rgb[0], rgb[1], rgb[2], 255],
                _ => track,
            };
            let i = (((top + y) * w + x0 + x) * 4) as usize;
            rgba[i..i + 4].copy_from_slice(&c);
        }
    }
}

/// One bar on its own (`BAR_W × BAR_H` at 2×), shown just before its item's value.
pub fn bar(level: Option<(f64, [u8; 3])>, dark_menu_bar: bool) -> BarsImage {
    let mut rgba = vec![0u8; (BAR_W * BAR_H * 4) as usize];
    draw_bar(&mut rgba, BAR_W, 0, 0, level, dark_menu_bar);
    BarsImage { width: BAR_W, height: BAR_H, rgba }
}

/// The menu bar's items by default: CPU temperature, fan, system power.
pub const DEFAULT_ITEMS: [&str; 3] = ["@temp", "@fan", "@power"];

/// Redraw the menu-bar title now? Each redraw costs AppKit ~30 ms of main-thread time (the item
/// and its copies for every display and Space; test 9), so small wobbles (±10 rpm, ±0.1 W) wait
/// up to `HOLD_S`. Now: items added or removed, a reading appearing or going ("–"). A bar moving
/// ≥ `BAR_STEP` of its scale waits until `MIN_GAP_S` after the last redraw, so a fan that keeps
/// ramping costs at most one redraw per `MIN_GAP_S`. `prev`/`next`: (bar level, text) per item.
pub fn redraw_now(prev: &[(Option<f64>, String)], next: &[(Option<f64>, String)], age_s: f64) -> bool {
    if prev.len() != next.len() {
        return true;
    }
    let mut differs = false;
    for ((pl, pt), (nl, nt)) in prev.iter().zip(next) {
        if (pt == "–") != (nt == "–") {
            return true;
        }
        match (pl, nl) {
            (Some(a), Some(b)) if (a - b).abs() >= BAR_STEP && age_s >= MIN_GAP_S => return true,
            (Some(_), None) | (None, Some(_)) => return true,
            _ => {}
        }
        differs |= pt != nt;
    }
    differs && age_s >= HOLD_S
}

pub const HOLD_S: f64 = 3.0;
pub const MIN_GAP_S: f64 = 2.0;
pub const BAR_STEP: f64 = 0.05;

/// One menu-bar item: its bar (fill 0..=1 and colour; `None` = track only), its short text,
/// and its line in the menu's key.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub text: String,
    pub level: Option<(f64, [u8; 3])>,
    pub rgb: [u8; 3],
    pub legend: String,
}

const CPU_ORANGE: [u8; 3] = [0xff, 0x8a, 0x65];
const CLOCK_BLUE: [u8; 3] = [0x8b, 0x9b, 0xff];
const MEM_PURPLE: [u8; 3] = [0xd0, 0x8b, 0xff];
const ELEC_CYAN: [u8; 3] = [0x5e, 0xe7, 0xff];

/// Each id is a built-in (`@temp`, `@fan`, `@power`) or any metric id; unknown ids and missing
/// readings show "–" and say "no reading" in the key.
pub fn items(ids: &[String], s: &Snapshot, info: &[MetricInfo], samples: &[Sample]) -> Vec<Item> {
    let value = |id: &str| fin(samples.iter().find(|x| x.id == id).map(|x| x.value));
    let key = legend(s);
    ids.iter()
        .map(|id| match id.as_str() {
            "@temp" => {
                let t = temp_of(s);
                Item { text: t.map_or("–".into(), |t| format!("{t:.0}°")), level: levels(s)[0], rgb: key[0].1, legend: key[0].0.clone() }
            }
            "@fan" => Item { text: fin(s.fan_rpm).map_or("–".into(), |r| format!("{} rpm", group(r))), level: levels(s)[1], rgb: TEAL, legend: key[1].0.clone() },
            "@power" => Item { text: fin(s.power_system).map_or("–".into(), |w| format!("{w:.1} W")), level: levels(s)[2], rgb: YELLOW, legend: key[2].0.clone() },
            _ => {
                let m = info.iter().find(|m| &m.id == id);
                let label = m.map_or(id.clone(), |m| m.label.clone());
                let (Some(m), Some(v)) = (m, value(id)) else {
                    return Item { text: "–".into(), level: None, rgb: m.map_or(ELEC_CYAN, |m| colour(m, 0.0)), legend: format!("{label}  no reading") };
                };
                let full = match m.unit {
                    Unit::Celsius => Some(TEMP_FULL),
                    Unit::Watt => Some(POWER_FULL),
                    Unit::Percent => Some(100.0),
                    Unit::Rpm => Some(fan_full(s)),
                    Unit::MHz => value(&format!("{id}-max")),
                    Unit::Bytes if id == "mem.used" || id == "mem.available" => value("mem.total"),
                    _ => None,
                }
                .filter(|f| *f > 0.0);
                let rgb = colour(m, v);
                let (short, long) = (format_short(v, m.unit), format_long(v, m.unit));
                let scale = full.map(|f| format!("  (bar: 0–{})", format_long(f, m.unit))).unwrap_or_default();
                Item { text: short, level: full.map(|f| (v / f, rgb)), rgb, legend: format!("{label}  {long}{scale}") }
            }
        })
        .collect()
}

fn colour(m: &MetricInfo, v: f64) -> [u8; 3] {
    match m.group {
        Group::Temperature => temp_colour(v),
        Group::Fan => TEAL,
        Group::Power => YELLOW,
        Group::Load => CPU_ORANGE,
        Group::Clock => CLOCK_BLUE,
        Group::Memory => MEM_PURPLE,
        Group::Voltage | Group::Current => ELEC_CYAN,
    }
}

fn format_short(v: f64, unit: Unit) -> String {
    match unit {
        Unit::Celsius => format!("{v:.0}°"),
        _ => format_long(v, unit),
    }
}

fn format_long(v: f64, unit: Unit) -> String {
    match unit {
        Unit::Celsius => format!("{v:.0} °C"),
        Unit::Watt => format!("{v:.1} W"),
        Unit::Ampere => format!("{v:.2} A"),
        Unit::Volt => format!("{v:.2} V"),
        Unit::MHz => format!("{} MHz", group(v)),
        Unit::Percent => format!("{v:.0} %"),
        Unit::Bytes => format!("{:.1} GB", v / 1073741824.0),
        Unit::Rpm => format!("{} rpm", group(v)),
        Unit::Count => group(v),
        Unit::BytesPerSecond if v >= 1e9 => format!("{:.1} GB/s", v / 1e9),
        Unit::BytesPerSecond => format!("{:.0} MB/s", v / 1e6),
    }
}

/// The menu's key to the bars, left to right: what each shows, its value now, and the bar's
/// scale, with the bar's colour (for a swatch).
pub fn legend(s: &Snapshot) -> [(String, [u8; 3]); 3] {
    let temp_name = if fin(s.cpu_die).is_some() { "CPU temperature" } else { "Hottest sensor" };
    let temp = match temp_of(s) {
        Some(t) => (format!("{temp_name}  {t:.0} °C  (bar: 0–{TEMP_FULL:.0} °C)"), temp_colour(t)),
        None => ("Temperature  no reading".into(), GREEN),
    };
    let fan = match fin(s.fan_rpm) {
        Some(r) => (format!("Fan  {} rpm  (bar: 0–{} rpm)", group(r), group(fan_full(s))), TEAL),
        None => ("Fan  no reading".into(), TEAL),
    };
    let power = match fin(s.power_system) {
        Some(w) => (format!("System power  {w:.1} W  (bar: 0–{POWER_FULL:.0} W)"), YELLOW),
        None => ("System power  no reading".into(), YELLOW),
    };
    [temp, fan, power]
}

/// A 16 pt (32 px) rounded square in `rgb`: the legend's swatch for one bar.
pub fn swatch(rgb: [u8; 3]) -> BarsImage {
    const N: u32 = 32;
    const R: i64 = 6;
    let mut rgba = vec![0u8; (N * N * 4) as usize];
    for y in 0..N {
        for x in 0..N {
            // Outside a corner's quarter circle (half-pixel centres, doubled) stays clear.
            let (xi, yi, n) = (x as i64, y as i64, N as i64);
            let (cx, cy) = (xi.clamp(R, n - R - 1), yi.clamp(R, n - R - 1));
            let (dx, dy) = (2 * (xi - cx), 2 * (yi - cy));
            if dx * dx + dy * dy > (2 * R) * (2 * R) {
                continue;
            }
            let i = ((y * N + x) * 4) as usize;
            rgba[i..i + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
    }
    BarsImage { width: N, height: N, rgba }
}

/// `siliconfan --hidden` (the login item) starts with no window: menu bar only.
pub fn wants_hidden(argv: &[String]) -> bool {
    argv.iter().any(|a| a == "--hidden")
}

#[cfg(test)]
mod tests {
    use super::*;
    use siliconfan_core::snapshot::Snapshot;

    fn px(img: &BarsImage, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * img.width + x) * 4) as usize;
        img.rgba[i..i + 4].try_into().unwrap()
    }

    fn defaults(s: &Snapshot) -> Vec<Item> {
        items(&DEFAULT_ITEMS.iter().map(|i| i.to_string()).collect::<Vec<_>>(), s, &[], &[])
    }

    fn texts(s: &Snapshot) -> Vec<String> {
        defaults(s).into_iter().map(|i| i.text).collect()
    }

    #[test]
    fn default_texts_fall_back_to_hottest_and_show_missing() {
        assert_eq!(texts(&Snapshot { temp_max: Some(84.0), fan_rpm: Some(7199.0), ..Snapshot::default() }), ["84°", "7 199 rpm", "–"]);
        assert_eq!(texts(&Snapshot::default()), ["–", "–", "–"]);
        assert_eq!(texts(&Snapshot { power_system: Some(24.84), ..Snapshot::default() })[2], "24.8 W");
    }

    #[test]
    fn legend_names_each_bar_in_order_with_value_and_scale() {
        let s = Snapshot { cpu_die: Some(47.2), fan_rpm: Some(3980.0), fan_max: Some(7199.0), power_system: Some(6.43), ..Snapshot::default() };
        let l = legend(&s);
        assert_eq!(l.clone().map(|(t, _)| t), [
            "CPU temperature  47 °C  (bar: 0–100 °C)".to_string(),
            "Fan  3 980 rpm  (bar: 0–7 199 rpm)".to_string(),
            "System power  6.4 W  (bar: 0–30 W)".to_string(),
        ]);
        assert_eq!(l[0].1, GREEN);
        assert_eq!(l[1].1, TEAL);
        assert_eq!(l[2].1, YELLOW);
    }

    #[test]
    fn legend_without_data() {
        let s = Snapshot { temp_max: Some(85.0), ..Snapshot::default() };
        let l = legend(&s);
        assert_eq!(l[0], ("Hottest sensor  85 °C  (bar: 0–100 °C)".to_string(), RED));
        assert_eq!(l[1].0, "Fan  no reading");
        assert_eq!(l[2].0, "System power  no reading");
    }

    #[test]
    fn swatch_is_a_filled_rounded_square() {
        let sw = swatch(TEAL);
        assert_eq!((sw.width, sw.height), (32, 32));
        let at = |x: u32, y: u32| sw.rgba[((y * 32 + x) * 4) as usize..][..4].to_vec();
        assert_eq!(at(16, 16), vec![0x40, 0xe0, 0xc4, 255]);
        assert_eq!(at(0, 0)[3], 0, "rounded corner");
    }

    fn info(id: &str, label: &str, group: Group, unit: Unit) -> MetricInfo {
        MetricInfo::new(id, label, group, unit)
    }

    fn sample(id: &str, value: f64) -> Sample {
        Sample { id: id.into(), value }
    }

    #[test]
    fn default_items_are_temp_fan_power_each_with_its_bar() {
        let s = Snapshot { cpu_die: Some(47.2), fan_rpm: Some(3980.0), fan_max: Some(7199.0), power_system: Some(6.43), ..Snapshot::default() };
        let ids: Vec<String> = DEFAULT_ITEMS.iter().map(|i| i.to_string()).collect();
        let v = items(&ids, &s, &[], &[]);
        assert_eq!(v.iter().map(|i| i.text.as_str()).collect::<Vec<_>>(), ["47°", "3 980 rpm", "6.4 W"]);
        assert_eq!(v[0].level, Some((47.2 / 100.0, GREEN)));
        assert_eq!(v[1].level.map(|l| l.1), Some(TEAL));
        assert_eq!(v[2].level, Some((6.43 / 30.0, YELLOW)));
        assert_eq!(v[1].legend, "Fan  3 980 rpm  (bar: 0–7 199 rpm)");
    }

    #[test]
    fn any_sensor_can_be_an_item() {
        let infos = [
            info("gpu.die.max", "GPU die (hottest)", Group::Temperature, Unit::Celsius),
            info("cpu.load.total", "CPU load (all)", Group::Load, Unit::Percent),
            info("cpu.freq.policy4", "Avalanche ×4 clock", Group::Clock, Unit::MHz),
            info("cpu.freq.policy4-max", "max", Group::Clock, Unit::MHz),
            info("mem.used", "Memory used", Group::Memory, Unit::Bytes),
            info("mem.total", "Memory total", Group::Memory, Unit::Bytes),
            info("battery.voltage", "Battery voltage", Group::Voltage, Unit::Volt),
        ];
        let samples = [
            sample("gpu.die.max", 83.0),
            sample("cpu.load.total", 12.4),
            sample("cpu.freq.policy4", 1752.0),
            sample("cpu.freq.policy4-max", 3504.0),
            sample("mem.used", 6.0 * 1073741824.0),
            sample("mem.total", 8.0 * 1073741824.0),
            sample("battery.voltage", 12.857),
        ];
        let ids: Vec<String> = ["gpu.die.max", "cpu.load.total", "cpu.freq.policy4", "mem.used", "battery.voltage"].iter().map(|i| i.to_string()).collect();
        let v = items(&ids, &Snapshot::default(), &infos, &samples);
        assert_eq!(v.iter().map(|i| i.text.as_str()).collect::<Vec<_>>(), ["83°", "12 %", "1 752 MHz", "6.0 GB", "12.86 V"]);
        assert_eq!(v[0].level, Some((0.83, RED)), "temperatures keep the warning colours");
        assert_eq!(v[1].level.map(|l| l.0), Some(0.124));
        assert_eq!(v[2].level.map(|l| l.0), Some(0.5), "clock: 0 to the cluster's max");
        assert_eq!(v[3].level.map(|l| l.0), Some(0.75), "memory used: 0 to total");
        assert_eq!(v[4].level.map(|l| l.0), None, "no natural scale: value only, bar shows the track");
        assert_eq!(v[0].legend, "GPU die (hottest)  83 °C  (bar: 0–100 °C)");
        assert_eq!(v[4].legend, "Battery voltage  12.86 V");
    }

    #[test]
    fn a_sensor_with_no_reading_says_so() {
        let infos = [info("smc.TB0T", "Battery", Group::Temperature, Unit::Celsius)];
        let v = items(&["smc.TB0T".into(), "gone.sensor".into()], &Snapshot::default(), &infos, &[]);
        assert_eq!(v[0].text, "–");
        assert_eq!(v[0].level, None);
        assert_eq!(v[0].legend, "Battery  no reading");
        assert_eq!(v[1].legend, "gone.sensor  no reading");
    }

    #[test]
    fn one_bar_image_per_item() {
        let b = bar(Some((1.0, TEAL)), true);
        assert_eq!((b.width, b.height), (BAR_W, BAR_H));
        assert_eq!(&b.rgba[..4], &[0, 0, 0, 0], "rounded corner");
        let mid = ((BAR_H / 2 * BAR_W + BAR_W / 2) * 4) as usize;
        assert_eq!(&b.rgba[mid..mid + 4], &[0x40, 0xe0, 0xc4, 255]);
        let empty = bar(None, false);
        assert_eq!(&empty.rgba[mid..mid + 4], &[0, 0, 0, 41], "track on a light menu bar");
    }

    #[test]
    fn temp_colour_thresholds() {
        let at = |t: f64| defaults(&Snapshot { cpu_die: Some(t), ..Snapshot::default() })[0].level.unwrap().1;
        assert_eq!(at(59.0), GREEN);
        assert_eq!(at(60.0), ORANGE);
        assert_eq!(at(80.0), RED);
    }

    #[test]
    fn nan_is_no_reading_and_a_fan_without_max_uses_the_usual_scale() {
        let s = Snapshot { cpu_die: Some(f64::NAN), fan_rpm: Some(3600.0), power_system: Some(f64::INFINITY), ..Snapshot::default() };
        let v = defaults(&s);
        assert_eq!(v.iter().map(|i| i.text.as_str()).collect::<Vec<_>>(), ["–", "3 600 rpm", "–"]);
        assert_eq!((v[0].level, v[2].level), (None, None), "track only");
        let fan = v[1].level.unwrap().0;
        assert!((fan - 3600.0 / FAN_FULL).abs() < 1e-9, "no max: 0–{FAN_FULL}, not an empty bar ({fan})");
        assert!(legend(&s)[1].0.contains("(bar: 0–7 199 rpm)"));
    }

    #[test]
    fn fan_bar_full_at_max_and_half_at_half() {
        let full = defaults(&Snapshot { fan_rpm: Some(7199.0), fan_max: Some(7199.0), ..Snapshot::default() })[1].level;
        assert_eq!(px(&bar(full, true), BAR_W / 2, 2), [0x40, 0xe0, 0xc4, 255]);
        let half = defaults(&Snapshot { fan_rpm: Some(3600.0), fan_max: Some(7200.0), ..Snapshot::default() })[1].level;
        assert_ne!(px(&bar(half, true), BAR_W / 2, 2)[3], 255, "half a bar leaves the top as track");
    }

    #[test]
    fn power_bar_scale_is_30_watts_and_clamps() {
        let l = defaults(&Snapshot { power_system: Some(45.0), ..Snapshot::default() })[2].level;
        assert_eq!(l.unwrap().0, 1.5);
        assert_eq!(px(&bar(l, true), BAR_W / 2, 2), [0xff, 0xd0, 0x60, 255], "clamped full");
    }

    #[test]
    fn small_value_still_shows() {
        assert_eq!(px(&bar(Some((0.0003, YELLOW)), true), BAR_W / 2, BAR_H - 2)[3], 255);
    }

    #[test]
    fn hidden_flag() {
        assert!(wants_hidden(&["siliconfan".into(), "--hidden".into()]));
        assert!(!wants_hidden(&["siliconfan".into()]));
    }

    #[test]
    fn menu_bar_holds_small_wobbles_but_not_real_changes() {
        let v = |l: f64, t: &str| (Some(l), t.to_string());
        let shown = vec![v(0.47, "47°"), v(0.553, "3 980 rpm"), v(0.213, "6.4 W")];
        // ±10 rpm and 0.1 W: held for up to 3 s, then shown.
        let wobble = vec![v(0.47, "47°"), v(0.554, "3 990 rpm"), v(0.217, "6.5 W")];
        assert!(!redraw_now(&shown, &wobble, 1.0));
        assert!(redraw_now(&shown, &wobble, 3.0));
        // Nothing changed: never.
        assert!(!redraw_now(&shown, &shown, 60.0));
        // Fan ramps 500 rpm (7 % of its scale): once 2 s have passed since the last redraw.
        let ramp = vec![v(0.47, "47°"), v(0.623, "4 480 rpm"), v(0.213, "6.4 W")];
        assert!(!redraw_now(&shown, &ramp, 1.0));
        assert!(redraw_now(&shown, &ramp, 2.0));
        // A reading lost or an item added: now.
        let lost = vec![v(0.47, "47°"), (None, "–".into()), v(0.213, "6.4 W")];
        assert!(redraw_now(&shown, &lost, 0.1));
        assert!(redraw_now(&shown, &shown[..2], 0.1));
    }
}
