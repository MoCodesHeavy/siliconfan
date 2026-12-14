// SiliconFan desktop app: forwards siliconfand's live metrics to the web UI.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod commands;
mod fanout;
#[cfg(target_os = "linux")]
mod glass;
mod menubar;
mod tray;
#[cfg(target_os = "linux")]
mod kwin;
#[cfg(target_os = "macos")]
mod macos;

use std::time::Duration;

use siliconfan_client::conn::{subscribe, Event};
use siliconfan_core::ipc::Response;
use siliconfan_core::snapshot::snapshot;
use tauri::{Emitter, Manager};

#[derive(serde::Serialize, Clone)]
struct Service {
    up: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

/// Asks KWin to blur behind `w`. `None` = try again later (window not realized yet).
#[cfg(target_os = "linux")]
pub fn glass_on(w: &tauri::WebviewWindow) -> Option<String> {
    let result = w.gtk_window().map_err(|e| e.to_string()).and_then(|g| glass::enable(w.label(), &g));
    match result {
        Ok(()) => Some("kde-blur".into()),
        Err(e) if e.contains("not realized") => None,
        Err(e) => {
            eprintln!("siliconfan: no blur behind the {} window ({e}); solid background", w.label());
            Some("none".into())
        }
    }
}

/// Liquid Glass on macOS 26+ (NSVisualEffectView before): "macos-glass", which the UI treats
/// like "kde-blur" (see-through). Clear until the UI reports its Clear/Tinted setting.
#[cfg(target_os = "macos")]
pub fn glass_on(w: &tauri::WebviewWindow) -> Option<String> {
    Some(macos::glass_on(w, "clear"))
}

/// Per-window setup, at startup and whenever a freed window is built again (see `tray::window`).
/// Real glass: KWin blurs the desktop behind each see-through window ("none" → solid). GTK gives
/// a window a new Wayland surface each time it is shown again, so the request is repeated on
/// every map; a hidden window gets it when first shown. Returns the glass backend, if known.
pub fn prepare_window(w: &tauri::WebviewWindow) -> Option<String> {
    let backend = glass_on(w);
    #[cfg(target_os = "linux")]
    if let Ok(g) = w.gtk_window() {
        use gtk::prelude::WidgetExt;
        let w = w.clone();
        let label = w.label().to_string();
        g.connect_map(move |_| {
            let _ = glass_on(&w);
        });
        g.connect_unmap(move |_| glass::unmapped(&label));
    }
    backend
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn glass_on(_w: &tauri::WebviewWindow) -> Option<String> {
    Some("none".into())
}

fn main() {
    tauri::Builder::default()
        // First: a second `siliconfan` (widget, tray, launcher) just brings this one forward.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if tray::wants_mini(&argv) {
                tray::open_mini(app)
            } else {
                tray::open_main(app)
            }
        }))
        .manage(commands::AppState::default())
        .on_window_event(|w, ev| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = ev {
                if tray::hide_instead_of_close(w.label()) {
                    api.prevent_close();
                    tray::hide_window(w.app_handle(), w.label());
                }
            }
            // A hidden window always loses focus first: then the Dock icon may go.
            #[cfg(target_os = "macos")]
            if matches!(ev, tauri::WindowEvent::Focused(false) | tauri::WindowEvent::Destroyed) {
                macos::sync_dock_soon(w.app_handle());
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_history,
            commands::get_config,
            commands::set_config,
            commands::get_system_info,
            commands::get_info,
            commands::can_write,
            commands::start_recording,
            commands::stop_recording,
            commands::renderer_cpu,
            commands::glass_backend,
            commands::quit_app,
            commands::open_mini,
            commands::open_main,
            commands::hide_main,
            commands::set_minimize_to,
            commands::set_glass_style,
            commands::set_menubar_items,
        ])
        .setup(|app| {
            for w in app.webview_windows().values() {
                if let Some(backend) = prepare_window(w) {
                    if w.label() == "main" {
                        *app.state::<commands::AppState>().glass.lock().unwrap() = backend;
                    }
                }
            }
            #[cfg(target_os = "linux")]
            {
                // Free the windows while the screen is locked (see `tray::LockedAway`).
                let h = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let h1 = h.clone();
                    let on_lock = std::sync::Arc::new(move |locked: bool| {
                        let h2 = h1.clone();
                        let _ = h1.run_on_main_thread(move || {
                            if locked {
                                tray::screen_locked(&h2)
                            } else {
                                tray::screen_unlocked(&h2)
                            }
                        });
                    });
                    if let Err(e) = kwin::watch_lock(on_lock).await {
                        eprintln!("siliconfan: no screen-lock signal ({e}); windows stay loaded while locked");
                    }
                });
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = kwin::install_mini_rules("SiliconFan mini", "SiliconFan").await {
                        eprintln!("siliconfan: mini window can't stay on top here ({e})");
                    }
                    // KWin tells us when the main window is minimized ("Minimize to: Mini window").
                    let h = handle.clone();
                    let on_min = std::sync::Arc::new(move || {
                        let h2 = h.clone();
                        let _ = h.run_on_main_thread(move || {
                            let to = h2.state::<commands::AppState>().minimize_to.lock().unwrap().clone();
                            if tray::minimize_goes_to_mini(&to) {
                                tray::open_mini(&h2);
                            }
                        });
                    });
                    match kwin::serve_app(on_min).await {
                        Ok(conn) => {
                            handle.manage(conn); // kept for the app's life
                        }
                        Err(e) => eprintln!("siliconfan: no session D-Bus for minimize-to-mini ({e})"),
                    }
                });
            }
            match tray::build(app.handle()) {
                Ok(t) => {
                    app.manage(t);
                    tauri::async_runtime::spawn(tray::sync_mode(app.handle().clone()));
                }
                Err(e) => eprintln!("siliconfan: no tray icon ({e})"),
            }
            let argv: Vec<String> = std::env::args().collect();
            if menubar::wants_hidden(&argv) {
                // The login item: menu bar (tray) only until the user opens a window.
                tray::hide_window(app.handle(), "main");
            } else if tray::wants_mini(&argv) {
                tray::open_mini(app.handle());
            }
            if !tray::wants_mini(&argv) {
                tray::hide_window(app.handle(), "mini"); // hidden until asked for: free it
            }
            // No Dock icon while no window is shown (the login item starts that way).
            #[cfg(target_os = "macos")]
            macos::sync_dock(app.handle());
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut sent = fanout::InfoSent::default();
                let mut rx = subscribe(commands::SOCK.into(), Duration::from_secs(2));
                let mut first = true;
                let mut shown_before: std::collections::HashMap<String, bool> = std::collections::HashMap::new();
                while let Some(ev) = rx.recv().await {
                    match ev {
                        Event::Connected => {
                            let _ = handle.emit("service", Service { up: true, reason: None });
                            tauri::async_runtime::spawn(tray::sync_mode(handle.clone()));
                        }
                        Event::Disconnected(reason) => {
                            let _ = handle.emit("service", Service { up: false, reason: Some(reason) });
                            if let Some(tray) = handle.try_state::<tray::Tray>() {
                                tray.show_down(); // never old numbers that look live
                                tray.set_can_write(false);
                            }
                        }
                        Event::Metrics(m) => {
                            if let Response::Metrics { t, info, samples, fans, .. } = &m {
                                if let Some(tray) = handle.try_state::<tray::Tray>() {
                                    tray.show(&snapshot(info, samples, fans), info, samples);
                                }
                                if first {
                                    eprintln!("siliconfan: first metrics: {} samples", samples.len());
                                    first = false;
                                }
                                let state = handle.state::<commands::AppState>();
                                let mut known = state.info.lock().unwrap();
                                if *known != *info {
                                    *known = info.clone();
                                }
                                drop(known);
                                let mut rec = state.recorder.lock().unwrap();
                                if let Some(r) = rec.as_mut() {
                                    if let Err(e) = r.record(*t, samples) {
                                        eprintln!("siliconfan: recording failed: {e}");
                                    }
                                }
                            }
                            // Only shown windows get live metrics: a hidden page parsing and
                            // re-rendering 300 sensors a second cost ~4 % CPU on the j493
                            // (test 9). On show, the UI fetches the gap from the daemon.
                            // The metric list goes only where it is new (see fanout).
                            let Response::Metrics { info, .. } = &m else { continue };
                            sent.tick(info);
                            // Serialized only when a window is shown: with every window hidden
                            // (the login item) a tick costs no JSON work.
                            let mut full: Option<serde_json::Value> = None;
                            let mut light: Option<serde_json::Value> = None;
                            let windows = handle.webview_windows();
                            sent.keep(windows.keys());
                            for (label, w) in windows {
                                // Unknown or minimized counts as hidden: a window nobody sees gets
                                // nothing (Mac round 2: a hidden app sometimes climbed to ~6 %
                                // while still being sent metrics).
                                let shown = w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false);
                                if shown_before.insert(label.clone(), shown) != Some(shown) {
                                    eprintln!("siliconfan: window {label} {}", if shown { "shown" } else { "hidden" });
                                }
                                let send = sent.window(&label, shown);
                                if send == fanout::Send::Nothing {
                                    continue;
                                }
                                let f = full.get_or_insert_with(|| serde_json::to_value(&m).unwrap_or_default());
                                let payload = match send {
                                    fanout::Send::WithInfo => &*f,
                                    _ => &*light.get_or_insert_with(|| {
                                        let mut v = f.clone();
                                        v["info"] = serde_json::Value::Null;
                                        v
                                    }),
                                };
                                let _ = handle.emit_to(label.as_str(), "metrics", payload);
                            }
                        }
                    }
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building SiliconFan")
        .run(|_app, _event| {
            // Hidden windows are destroyed (see `tray::may_free`): with none left the app keeps
            // running in the tray. Quit (`app.exit`) carries an exit code and still ends it.
            if let tauri::RunEvent::ExitRequested { code: None, api, .. } = &_event {
                api.prevent_exit();
            }
            // macOS doesn't start a second copy when the app is opened again (Finder,
            // Spotlight, `open`, the Dock): it sends "reopen" instead. Show the window then.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                tray::open_main(_app);
            }
        });
}
