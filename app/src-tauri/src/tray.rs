//! Tray icon: a live readout, open/mini/fan mode/quit. Always present while the app runs.
use siliconfan_core::config::Mode;
use siliconfan_core::metric::{MetricInfo, Sample};
use siliconfan_core::snapshot::Snapshot;
use tauri::menu::{CheckMenuItem, IconMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Emitter, Manager, Wry};

/// 5791.4 → "5 791" (a plain space between thousands, like the UI's `fmtRpm`).
pub fn group(v: f64) -> String {
    let digits = format!("{}", v.round().abs() as u64);
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// One line for the tray readout, e.g. "Fan 5 791 rpm · CPU 56 °C · SiliconFan".
pub fn tray_line(s: &Snapshot) -> String {
    let mut parts = Vec::new();
    if let Some(r) = s.fan_rpm {
        parts.push(format!("Fan {} rpm", group(r)));
    }
    match (s.cpu_die, s.temp_max) {
        (Some(c), _) => parts.push(format!("CPU {:.0} °C", c)),
        (None, Some(h)) => parts.push(format!("Hottest {:.0} °C", h)),
        _ => {}
    }
    if parts.is_empty() {
        return "SiliconFan".into();
    }
    parts.push(if s.controlling { "SiliconFan" } else { "Apple" }.into());
    parts.join(" · ")
}

/// The readout while the daemon is unreachable: never old numbers that look live.
pub const DOWN_LINE: &str = "SiliconFan · service not running";

/// The mini window has no close button; Alt+F4 or a KWin close only hides it (else it would be
/// gone for the session and the tray/toolbar/`--mini` could not bring it back).
pub fn hide_instead_of_close(label: &str) -> bool {
    label == "mini"
}

/// "Minimize to: Mini window" (Settings), as the UI last reported it.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn minimize_goes_to_mini(setting: &str) -> bool {
    setting == "mini"
}

pub struct Tray {
    icon: TrayIcon,
    readout: MenuItem<Wry>,
    auto: CheckMenuItem<Wry>,
    custom: CheckMenuItem<Wry>,
    #[allow(dead_code)] // macOS only
    menu: Menu<Wry>,
    /// macOS: the key to the menu-bar bars, one item per bar, after the "left to right" line.
    #[allow(dead_code)] // macOS only
    legend: std::sync::Mutex<Vec<IconMenuItem<Wry>>>,
    /// What the menu bar shows, in order: `@temp`, `@fan`, `@power` or any sensor id
    /// (Settings → Menu bar).
    #[allow(dead_code)] // macOS only
    items: std::sync::Mutex<Vec<String>>,
    /// What is shown now; each per-second update only touches what changed (test 9: the
    /// app's CPU while hidden is mostly this readout).
    shown: std::sync::Mutex<Shown>,
}

/// The macOS menu bar as last drawn: (bar level, text) per item, when, on a dark bar.
#[allow(dead_code)] // macOS only
type DrawnBar = (Vec<(Option<f64>, String)>, std::time::Instant, bool);

#[derive(Default)]
struct Shown {
    line: Option<String>,
    /// macOS menu bar as last drawn: (bar level, text) per item, when, and on a dark bar.
    #[allow(dead_code)] // macOS only
    bar: Option<DrawnBar>,
    #[allow(dead_code)] // macOS only
    legend: Vec<Option<(String, [u8; 3])>>,
}

/// Stores `new` in `slot` and says whether it differs from what was there.
fn changed<T: PartialEq>(slot: &mut Option<T>, new: T) -> bool {
    if slot.as_ref() == Some(&new) {
        return false;
    }
    *slot = Some(new);
    true
}

impl Tray {
    pub fn set_line(&self, line: &str) {
        if !changed(&mut self.shown.lock().unwrap().line, line.to_string()) {
            return;
        }
        let _ = self.readout.set_text(line);
        // Not on macOS: there the menu bar shows the values, and a new tooltip every second
        // made AppKit update the status item again (test 9). Linux ignores it.
        #[cfg(not(target_os = "macos"))]
        let _ = self.icon.set_tooltip(Some(line));
    }

    /// Live numbers: the menu readout everywhere; on macOS also the menu-bar items.
    #[allow(unused_variables)] // info/samples: macOS only
    pub fn show(&self, s: &Snapshot, info: &[MetricInfo], samples: &[Sample]) {
        self.set_line(&tray_line(s));
        #[cfg(target_os = "macos")]
        self.set_menubar(s, info, samples);
    }

    /// Daemon unreachable: never old numbers that look live.
    pub fn show_down(&self) {
        self.set_line(DOWN_LINE);
        #[cfg(target_os = "macos")]
        self.set_menubar(&Snapshot::default(), &[], &[]);
    }

    /// The menu bar's items (from Settings); an empty list means the defaults.
    #[allow(unused_variables)]
    pub fn set_items(&self, ids: Vec<String>) {
        #[cfg(target_os = "macos")]
        {
            let ids = if ids.is_empty() { crate::menubar::DEFAULT_ITEMS.iter().map(|i| i.to_string()).collect() } else { ids };
            *self.items.lock().unwrap() = ids;
        }
    }

    #[cfg(target_os = "macos")]
    fn set_menubar(&self, s: &Snapshot, info: &[MetricInfo], samples: &[Sample]) {
        use crate::menubar;
        let ids = self.items.lock().unwrap().clone();
        let items = menubar::items(&ids, s, info, samples);
        // Redrawn when anything changes, so a menu-bar appearance change shows within a second.
        let dark = crate::macos::menu_bar_is_dark(&self.icon);
        let next: Vec<(Option<f64>, String)> = items.iter().map(|i| (i.level.map(|(l, _)| l), i.text.clone())).collect();
        let mut shown = self.shown.lock().unwrap();
        let now = std::time::Instant::now();
        let redraw = match &shown.bar {
            None => true,
            Some((prev, at, was_dark)) => *was_dark != dark || menubar::redraw_now(prev, &next, now.duration_since(*at).as_secs_f64()),
        };
        if redraw {
            let parts: Vec<(menubar::BarsImage, String)> = items.iter().map(|i| (menubar::bar(i.level, dark), i.text.clone())).collect();
            crate::macos::set_status_items(&self.icon, parts);
            shown.bar = Some((next, now, dark));
        }
        crate::macos::sync_click_area(&self.icon);
        // The key in the menu: one line per item, rebuilt when the list changes.
        let mut legend = self.legend.lock().unwrap();
        if legend.len() != items.len() {
            for old in legend.drain(..) {
                let _ = self.menu.remove(&old);
            }
            for (n, _) in items.iter().enumerate() {
                if let Ok(it) = IconMenuItem::with_id(self.icon.app_handle(), format!("legend-{n}"), "…", false, None, None::<&str>) {
                    let _ = self.menu.insert(&it, 1 + n);
                    legend.push(it);
                }
            }
            shown.legend = vec![None; items.len()];
        }
        for ((it, slot), item) in legend.iter().zip(shown.legend.iter_mut()).zip(&items) {
            let old_rgb = slot.as_ref().map(|(_, c)| *c);
            if changed(slot, (item.legend.clone(), item.rgb)) {
                let _ = it.set_text(&item.legend);
                if old_rgb != Some(item.rgb) {
                    let sw = menubar::swatch(item.rgb);
                    let _ = it.set_icon(Some(tauri::image::Image::new_owned(sw.rgba, sw.width, sw.height)));
                }
            }
        }
    }

    pub fn set_mode(&self, controlling_custom: bool) {
        let _ = self.auto.set_checked(!controlling_custom);
        let _ = self.custom.set_checked(controlling_custom);
    }

    /// May the user change the fan mode (daemon says writable)?
    pub fn set_can_write(&self, yes: bool) {
        let _ = self.auto.set_enabled(yes);
        let _ = self.custom.set_enabled(yes);
    }
}

/// A hidden window would keep its WebKit page, renderer process and GPU buffers: about 0.5 GB
/// for the main window on Asahi, where GPU memory is RAM that can't be swapped (blanking the
/// page doesn't release it; a blank page also still cost ~1 % of a core). So a hidden window is
/// destroyed and built again from tauri.conf.json when shown; the UI loads the history it
/// missed from the daemon. The main page holds the recording indicator, so it is only hidden
/// while a recording runs.
pub fn may_free(label: &str, recording: bool) -> bool {
    !(label == "main" && recording)
}

/// Hides a window, freeing it when it may be.
pub fn hide_window(app: &AppHandle, label: &str) {
    let Some(w) = app.get_webview_window(label) else { return };
    let recording = app.state::<crate::commands::AppState>().recorder.lock().unwrap().is_some();
    if may_free(label, recording) {
        let _ = w.destroy();
    } else {
        let _ = w.hide();
    }
}

/// The window `label`, built again from the config if it was freed.
fn window(app: &AppHandle, label: &str) -> Option<tauri::WebviewWindow> {
    if let Some(w) = app.get_webview_window(label) {
        return Some(w);
    }
    let cfg = app.config().app.windows.iter().find(|c| c.label == label)?.clone();
    match tauri::WebviewWindowBuilder::from_config(app, &cfg).and_then(|b| b.build()) {
        Ok(w) => {
            crate::prepare_window(&w);
            Some(w)
        }
        Err(e) => {
            eprintln!("siliconfan: can't open the {label} window ({e})");
            None
        }
    }
}

/// The windows that were shown when the screen locked. A shown window keeps redrawing its charts
/// while nothing is displayed, and WebKit's unpresented frame buffers then pile up as GPU memory
/// (3.1 GB over a 37-minute lock on the J493), so they are freed for the lock.
#[derive(Default, Debug)]
pub struct LockedAway(Option<Vec<String>>);

impl LockedAway {
    /// On lock: keeps `shown` and says whether to free them (a repeated lock signal keeps the first list).
    pub fn lock(&mut self, shown: Vec<String>) -> bool {
        if self.0.is_some() {
            return false;
        }
        self.0 = Some(shown);
        true
    }

    /// On unlock: the windows to show again, once.
    pub fn unlock(&mut self) -> Vec<String> {
        self.0.take().unwrap_or_default()
    }
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn screen_locked(app: &AppHandle) {
    let shown: Vec<String> =
        app.webview_windows().into_iter().filter(|(_, w)| w.is_visible().unwrap_or(false)).map(|(l, _)| l).collect();
    let state = app.state::<crate::commands::AppState>();
    if state.locked_away.lock().unwrap().lock(shown.clone()) {
        for label in &shown {
            hide_window(app, label);
        }
    }
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn screen_unlocked(app: &AppHandle) {
    let back = app.state::<crate::commands::AppState>().locked_away.lock().unwrap().unlock();
    for label in back {
        if label == "main" {
            open_main(app);
        } else if let Some(w) = window(app, &label) {
            let _ = w.show();
        }
    }
}

/// `siliconfan --mini` opens the mini window (again: in the running app) instead of the main one.
pub fn wants_mini(argv: &[String]) -> bool {
    argv.iter().any(|a| a == "--mini")
}

/// Shows, unminimizes and focuses the main window (tray Open, second launch).
pub fn open_main(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(w) = window(app, "main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Shows the mini window and hides the main one.
pub fn open_mini(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(m) = window(app, "mini") {
        let _ = m.show();
        hide_window(app, "main");
    }
}

/// Double-click on the mini window: back to the full app.
pub fn open_main_from_mini(app: &AppHandle) {
    open_main(app);
    hide_window(app, "mini");
}

/// Stops any recording (flushing the file), then exits. The daemon keeps running.
pub fn quit(app: &AppHandle) {
    let state = app.state::<crate::commands::AppState>();
    let rec = state.recorder.lock().unwrap().take();
    if let Some(r) = rec {
        if let Err(e) = r.finish() {
            eprintln!("siliconfan: could not finish recording: {e}");
        }
    }
    app.exit(0);
}

/// Mirrors the daemon's configured mode into the tray check items.
pub async fn sync_mode(app: AppHandle) {
    let mode = crate::commands::get_config().await.map(|c| c.mode);
    let writable = crate::commands::can_write().await.unwrap_or(false);
    if let Some(t) = app.try_state::<Tray>() {
        if let Ok(m) = mode {
            t.set_mode(m == Mode::Custom);
        }
        t.set_can_write(writable);
    }
}

async fn set_mode(app: AppHandle, mode: Mode) {
    let result = async {
        let mut c = crate::commands::get_config().await?;
        c.mode = mode;
        crate::commands::write_config(c.clone()).await?;
        Ok::<_, String>(c)
    }
    .await;
    match result {
        Ok(c) => {
            let _ = app.emit("config", &c); // every window's UI shows the new mode
        }
        Err(e) => {
            let _ = app.emit_to("main", "toast", serde_json::json!({ "text": format!("Could not change fan mode: {e}"), "error": true }));
        }
    }
    sync_mode(app).await;
}

pub fn build(app: &AppHandle) -> tauri::Result<Tray> {
    let readout = MenuItem::with_id(app, "readout", "SiliconFan", false, None::<&str>)?;
    let auto = CheckMenuItem::with_id(app, "mode-auto", "Auto", false, true, None::<&str>)?;
    let custom = CheckMenuItem::with_id(app, "mode-custom", "Custom", false, false, None::<&str>)?;
    let fan = Submenu::with_items(app, "Fan", true, &[&auto, &custom])?;
    let menu = Menu::with_items(
        app,
        &[
            &readout,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "open", "Open SiliconFan", true, None::<&str>)?,
            &MenuItem::with_id(app, "mini", "Mini window", true, None::<&str>)?,
            &fan,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?,
        ],
    )?;
    // macOS: a key to the menu-bar items, left to right (the lines follow this one; see
    // `set_menubar`).
    #[cfg(target_os = "macos")]
    {
        let head = MenuItem::with_id(app, "legend-head", "In the menu bar, left to right:", false, None::<&str>)?;
        let sep = PredefinedMenuItem::separator(app)?;
        menu.prepend_items(&[&head, &sep])?;
    }
    let mut b = TrayIconBuilder::with_id("siliconfan").menu(&menu).tooltip("SiliconFan").on_menu_event(|app, ev| {
        let app = app.clone();
        match ev.id().as_ref() {
            "open" => open_main(&app),
            "mini" => open_mini(&app),
            "mode-auto" => {
                tauri::async_runtime::spawn(set_mode(app, Mode::Auto));
            }
            "mode-custom" => {
                tauri::async_runtime::spawn(set_mode(app, Mode::Custom));
            }
            "quit" => quit(&app),
            _ => {}
        }
    });
    if let Some(icon) = app.default_window_icon() {
        b = b.icon(icon.clone());
    }
    let icon = b.build(app)?;
    // macOS: the bars and numbers are the title (see `macos::set_status_items`), no app icon.
    #[cfg(target_os = "macos")]
    let _ = icon.set_icon(None);
    let items = std::sync::Mutex::new(crate::menubar::DEFAULT_ITEMS.iter().map(|i| i.to_string()).collect());
    Ok(Tray { icon, readout, auto, custom, menu, legend: Default::default(), items, shown: Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_windows_are_freed_except_main_while_recording() {
        assert!(may_free("main", false));
        assert!(!may_free("main", true));
        assert!(may_free("mini", true), "the mini page has no recording state");
    }

    #[test]
    fn locking_frees_the_shown_windows_and_unlocking_brings_them_back_once() {
        let mut l = LockedAway::default();
        assert_eq!(l.unlock(), Vec::<String>::new(), "never locked: nothing to show");
        assert!(l.lock(vec!["main".into()]));
        assert!(!l.lock(vec![]), "the repeated signal (second D-Bus path) keeps the first list");
        assert_eq!(l.unlock(), vec!["main".to_string()]);
        assert_eq!(l.unlock(), Vec::<String>::new(), "unlock signal repeated: shown once");
        assert!(l.lock(vec![]), "locked with every window hidden");
        assert_eq!(l.unlock(), Vec::<String>::new());
    }

    #[test]
    fn only_changes_are_pushed_to_the_tray() {
        let mut slot = None;
        assert!(changed(&mut slot, "47°".to_string()));
        assert!(!changed(&mut slot, "47°".to_string()));
        assert!(changed(&mut slot, "48°".to_string()));
        assert_eq!(slot.as_deref(), Some("48°"));
    }

    #[test]
    fn line_full() {
        let s = Snapshot { fan_rpm: Some(5791.4), cpu_die: Some(55.6), controlling: true, ..Snapshot::default() };
        assert_eq!(tray_line(&s), "Fan 5 791 rpm · CPU 56 °C · SiliconFan");
    }

    #[test]
    fn line_hottest_fallback_and_apple() {
        let s = Snapshot { temp_max: Some(48.2), controlling: false, ..Snapshot::default() };
        assert_eq!(tray_line(&s), "Hottest 48 °C · Apple");
    }

    #[test]
    fn mini_flag() {
        assert!(wants_mini(&["siliconfan".into(), "--mini".into()]));
        assert!(!wants_mini(&["siliconfan".into()]));
    }

    #[test]
    fn line_when_service_down() {
        assert_eq!(DOWN_LINE, "SiliconFan · service not running");
    }

    #[test]
    fn closing_the_mini_window_only_hides_it() {
        assert!(hide_instead_of_close("mini"));
        assert!(!hide_instead_of_close("main")); // the UI decides for main (tray or quit)
    }

    #[test]
    fn minimized_main_goes_to_mini_only_when_set() {
        assert!(minimize_goes_to_mini("mini"));
        assert!(!minimize_goes_to_mini("taskbar"));
        assert!(!minimize_goes_to_mini(""));
    }

    #[test]
    fn line_empty() {
        assert_eq!(tray_line(&Snapshot::default()), "SiliconFan");
    }
}
