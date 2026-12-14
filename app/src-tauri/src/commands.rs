//! Commands the UI calls (`invoke`). Each talks to siliconfand over the socket.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Instant, SystemTime};

use siliconfan_client::conn::Client;
use siliconfan_client::recorder::Recorder;
use siliconfan_core::config::Config;
use siliconfan_core::ipc::{Request, Response};
use siliconfan_core::metric::MetricInfo;
use siliconfan_core::sysinfo::SystemInfo;

#[cfg(not(target_os = "macos"))]
pub const SOCK: &str = "/run/siliconfan/siliconfan.sock";
#[cfg(target_os = "macos")]
pub const SOCK: &str = "/var/run/siliconfan/siliconfan.sock";
/// CPU time units per second: Linux clock ticks (`getconf CLK_TCK`, 100 on arm64/x86 Linux);
/// nanoseconds on macOS.
#[cfg(not(target_os = "macos"))]
const CPU_UNITS_PER_SEC: f64 = 100.0;
#[cfg(target_os = "macos")]
const CPU_UNITS_PER_SEC: f64 = 1e9;

/// CPU time used so far by this app and its web content processes, in [`CPU_UNITS_PER_SEC`].
#[cfg(not(target_os = "macos"))]
fn app_cpu_units() -> u64 {
    siliconfan_client::procstat::tree_cpu_jiffies(std::path::Path::new("/proc"), std::process::id())
}
#[cfg(target_os = "macos")]
fn app_cpu_units() -> u64 {
    crate::macos::tree_cpu_ns(std::process::id() as i32)
}

#[derive(Default)]
pub struct AppState {
    pub recorder: Mutex<Option<Recorder>>,
    /// Metric list from the latest Metrics message (the CSV header).
    pub info: Mutex<Vec<MetricInfo>>,
    cpu: Mutex<Option<(Instant, u64)>>,
    /// "kde-blur" when KWin blurs the desktop behind the window, else "none" (set at startup).
    pub glass: Mutex<String>,
    /// "taskbar" or "mini" (Settings → Minimize to), reported by the UI.
    pub minimize_to: Mutex<String>,
    /// Windows freed while the screen is locked, shown again on unlock (see `tray::LockedAway`).
    pub locked_away: Mutex<crate::tray::LockedAway>,
}

async fn call(req: Request) -> Result<Response, String> {
    match Client::new(SOCK).request(&req).await {
        Ok(Response::Error { message }) => Err(message),
        Ok(r) => Ok(r),
        Err(e) => Err(format!("siliconfand isn't reachable: {e}")),
    }
}

fn unexpected(r: Response) -> String {
    format!("unexpected reply from siliconfand: {r:?}")
}

#[tauri::command]
pub async fn get_history(ids: Vec<String>, since: u64) -> Result<HashMap<String, Vec<(u64, f64)>>, String> {
    let mut out = HashMap::new();
    for id in ids {
        match call(Request::GetHistory { id, since }).await? {
            Response::History { id, points } => out.insert(id, points),
            r => return Err(unexpected(r)),
        };
    }
    Ok(out)
}

#[tauri::command]
pub async fn get_config() -> Result<Config, String> {
    match call(Request::GetConfig).await? {
        Response::Config { config } => Ok(config),
        r => Err(unexpected(r)),
    }
}

pub async fn write_config(config: Config) -> Result<(), String> {
    match call(Request::SetConfig { config }).await? {
        Response::Ok => Ok(()),
        r => Err(unexpected(r)),
    }
}

#[tauri::command]
pub async fn set_config(app: tauri::AppHandle, config: Config) -> Result<(), String> {
    write_config(config).await?;
    tauri::async_runtime::spawn(crate::tray::sync_mode(app)); // the tray's Auto/Custom follows
    Ok(())
}

/// The metric list, for a window that missed the one message carrying it.
#[tauri::command]
pub fn get_info(state: tauri::State<'_, AppState>) -> Vec<MetricInfo> {
    state.info.lock().unwrap().clone()
}

#[tauri::command]
pub async fn get_system_info() -> Result<SystemInfo, String> {
    match call(Request::GetSystemInfo).await? {
        Response::SystemInfo { info } => Ok(*info),
        r => Err(unexpected(r)),
    }
}

#[tauri::command]
pub async fn can_write() -> Result<bool, String> {
    match call(Request::CanWrite).await? {
        Response::CanWrite { allowed } => Ok(allowed),
        r => Err(unexpected(r)),
    }
}

/// `~/…` and the default folder resolve against $HOME.
fn csv_dir(dir: Option<String>) -> PathBuf {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()));
    match dir.filter(|d| !d.trim().is_empty()) {
        None => home.join("Documents/SiliconFan"),
        Some(d) => match d.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => PathBuf::from(d),
        },
    }
}

#[tauri::command]
pub fn start_recording(dir: Option<String>, state: tauri::State<AppState>) -> Result<String, String> {
    let mut rec = state.recorder.lock().unwrap();
    if rec.is_some() {
        return Err("already recording".into());
    }
    let info = state.info.lock().unwrap().clone();
    if info.is_empty() {
        return Err("no data yet — is siliconfand running?".into());
    }
    let (r, path) = Recorder::start(&csv_dir(dir), &info, SystemTime::now()).map_err(|e| e.to_string())?;
    *rec = Some(r);
    Ok(path.display().to_string())
}

#[tauri::command]
pub fn stop_recording(state: tauri::State<AppState>) -> Result<String, String> {
    let r = state.recorder.lock().unwrap().take().ok_or("not recording")?;
    r.finish().map(|p| p.display().to_string()).map_err(|e| e.to_string())
}

/// This app's CPU use (itself plus its WebKit processes), % of one core since the last call.
#[tauri::command]
pub fn renderer_cpu(state: tauri::State<AppState>) -> f64 {
    let now = (Instant::now(), app_cpu_units());
    let prev = state.cpu.lock().unwrap().replace(now);
    match prev {
        Some((t0, j0)) => {
            let secs = now.0.duration_since(t0).as_secs_f64();
            if secs <= 0.0 { 0.0 } else { now.1.saturating_sub(j0) as f64 / CPU_UNITS_PER_SEC / secs * 100.0 }
        }
        None => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_dir_defaults_and_expands_home() {
        std::env::set_var("HOME", "/home/x");
        assert_eq!(csv_dir(None), PathBuf::from("/home/x/Documents/SiliconFan"));
        assert_eq!(csv_dir(Some(" ".into())), PathBuf::from("/home/x/Documents/SiliconFan"));
        assert_eq!(csv_dir(Some("~/logs".into())), PathBuf::from("/home/x/logs"));
        assert_eq!(csv_dir(Some("/tmp/a".into())), PathBuf::from("/tmp/a"));
    }
}

/// The UI's Glass setting ("clear" or "tinted"): on macOS, Apple's clear or regular glass.
/// Elsewhere the UI's own tint does it all.
#[tauri::command]
pub fn set_glass_style(app: tauri::AppHandle, style: String) {
    #[cfg(target_os = "macos")]
    crate::macos::set_glass_style(&app, style);
    #[cfg(not(target_os = "macos"))]
    let _ = (app, style);
}

/// How the window's glass is made: "kde-blur" (see-through, KWin blurs behind),
/// "macos-glass" (Liquid Glass / NSVisualEffectView) or "none".
#[tauri::command]
pub fn glass_backend(state: tauri::State<AppState>) -> String {
    let g = state.glass.lock().unwrap();
    if g.is_empty() { "none".into() } else { g.clone() }
}

/// Quit from the UI (close button with "When closed: Quit"): stops recording, ends the app and tray.
#[tauri::command]
pub fn quit_app(app: tauri::AppHandle) {
    crate::tray::quit(&app);
}

#[tauri::command]
pub fn open_mini(app: tauri::AppHandle) {
    crate::tray::open_mini(&app);
}

/// Close button with "When closed: Tray": hides the main window (freeing it, see `tray::may_free`).
#[tauri::command]
pub fn hide_main(app: tauri::AppHandle) {
    crate::tray::hide_window(&app, "main");
}

#[tauri::command]
pub fn open_main(app: tauri::AppHandle) {
    crate::tray::open_main_from_mini(&app);
}

/// The UI reports "Minimize to" so the KWin minimize notice (Wayland) can act on it.
#[tauri::command]
pub fn set_minimize_to(setting: String, state: tauri::State<AppState>) {
    *state.minimize_to.lock().unwrap() = setting;
}

/// Settings → Menu bar: the items shown, in order (`@temp`, `@fan`, `@power` or sensor ids).
#[tauri::command]
pub fn set_menubar_items(app: tauri::AppHandle, items: Vec<String>) {
    use tauri::Manager;
    if let Some(t) = app.try_state::<crate::tray::Tray>() {
        t.set_items(items);
    }
}
