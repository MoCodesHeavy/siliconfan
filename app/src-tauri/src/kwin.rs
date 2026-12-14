//! KDE Wayland: GTK cannot keep a window above others or out of the taskbar there, so the app
//! asks KWin itself with a small script for the session (also places the mini window and keeps
//! it where it was dragged until KWin restarts).

const NAME: &str = "siliconfan-mini";
/// The app's own session-bus name; the KWin script tells it when the main window is minimized
/// (GTK never learns that on Wayland).
pub const APP_BUS: &str = "io.github.mocodesheavy.SiliconFanApp";
pub const APP_PATH: &str = "/io/github/mocodesheavy/SiliconFanApp";

/// The KWin script for the mini window titled `mini` and the main window titled `main`.
pub fn mini_script(mini: &str, main: &str) -> String {
    let caption = serde_json::to_string(mini).expect("a string serializes");
    let main = serde_json::to_string(main).expect("a string serializes");
    format!(
        r#"var last = null;
function onScreen(p, g) {{
  return workspace.screens.some(function (s) {{
    var r = s.geometry;
    return p.x >= r.x && p.y >= r.y && p.x + g.width <= r.x + r.width && p.y + g.height <= r.y + r.height;
  }});
}}
function fix(w) {{
  if (w.caption === {main} && w.normalWindow) {{
    w.minimizedChanged.connect(function () {{
      if (w.minimized) callDBus("{APP_BUS}", "{APP_PATH}", "{APP_BUS}", "MainMinimized");
    }});
    return;
  }}
  if (w.caption !== {caption}) return;
  w.keepAbove = true;
  w.skipTaskbar = true;
  w.skipPager = true;
  w.skipSwitcher = true;
  var g = w.frameGeometry;
  var a = workspace.clientArea(KWin.MaximizeArea, w);
  var p = last && onScreen(last, g) ? last : {{ x: a.x + a.width - g.width - 24, y: a.y + a.height - g.height - 24 }};
  w.frameGeometry = {{ x: p.x, y: p.y, width: g.width, height: g.height }};
  w.frameGeometryChanged.connect(function () {{ last = {{ x: w.frameGeometry.x, y: w.frameGeometry.y }}; }});
}}
workspace.windowAdded.connect(fix);
workspace.windowList().forEach(fix);
"#
    )
}

pub struct AppIface(pub std::sync::Arc<dyn Fn() + Send + Sync>);

#[zbus::interface(name = "io.github.mocodesheavy.SiliconFanApp")]
impl AppIface {
    /// Called by the KWin script when the main window gets minimized.
    fn main_minimized(&self) {
        (self.0)();
    }
}

/// Serves `MainMinimized` on the session bus for the KWin script. Keep the connection alive.
pub async fn serve_app(on_minimized: std::sync::Arc<dyn Fn() + Send + Sync>) -> zbus::Result<zbus::Connection> {
    zbus::connection::Builder::session()?.name(APP_BUS)?.serve_at(APP_PATH, AppIface(on_minimized))?.build().await
}

/// Calls `on_change(locked)` whenever the screen locks or unlocks (the ScreenSaver service's
/// ActiveChanged, which KDE sends on two object paths: the receiver must tolerate repeats).
pub async fn watch_lock(on_change: std::sync::Arc<dyn Fn(bool) + Send + Sync>) -> zbus::Result<()> {
    use futures_util::StreamExt;
    let bus = zbus::Connection::session().await?;
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.ScreenSaver")?
        .member("ActiveChanged")?
        .build();
    let mut stream = zbus::MessageStream::for_match_rule(rule, &bus, None).await?;
    while let Some(msg) = stream.next().await {
        if let Ok(locked) = msg?.body().deserialize::<bool>() {
            on_change(locked);
        }
    }
    Ok(())
}

/// Loads (or reloads) the script into KWin. Errors just mean: not KDE, or no KWin scripting.
pub async fn install_mini_rules(mini: &str, main: &str) -> Result<(), String> {
    let dir = std::env::var("XDG_RUNTIME_DIR").map_err(|e| e.to_string())?;
    let path = std::path::Path::new(&dir).join("siliconfan-kwin-mini.js");
    std::fs::write(&path, mini_script(mini, main)).map_err(|e| e.to_string())?;
    let bus = zbus::Connection::session().await.map_err(|e| e.to_string())?;
    let scripting = |m: &'static str| (Some("org.kde.KWin"), "/Scripting", Some("org.kde.kwin.Scripting"), m);
    let (d, p, i, m) = scripting("unloadScript");
    let _ = bus.call_method(d, p, i, m, &(NAME,)).await; // an older copy from a previous launch
    let (d, p, i, m) = scripting("loadScript");
    let id: i32 = bus
        .call_method(d, p, i, m, &(path.to_string_lossy().as_ref(), NAME))
        .await
        .map_err(|e| e.to_string())?
        .body()
        .deserialize()
        .map_err(|e| e.to_string())?;
    let script = format!("/Scripting/Script{id}");
    bus.call_method(Some("org.kde.KWin"), script.as_str(), Some("org.kde.kwin.Script"), "run", &())
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_targets_the_mini_window_only() {
        let js = mini_script("SiliconFan mini", "SiliconFan");
        assert!(js.contains("\"SiliconFan mini\""));
        for k in ["keepAbove = true", "skipTaskbar = true", "skipPager = true", "windowAdded.connect"] {
            assert!(js.contains(k), "{k}");
        }
    }

    #[test]
    fn script_drops_a_saved_spot_that_is_off_every_screen() {
        let js = mini_script("SiliconFan mini", "SiliconFan");
        assert!(js.contains("workspace.screens"));
        assert!(js.contains("onScreen(last"));
    }

    #[test]
    fn script_reports_main_window_minimize_to_the_app() {
        let js = mini_script("SiliconFan mini", "SiliconFan");
        assert!(js.contains("minimizedChanged"));
        assert!(js.contains(&format!("callDBus(\"{APP_BUS}\", \"{APP_PATH}\", \"{APP_BUS}\", \"MainMinimized\")")));
    }
}
