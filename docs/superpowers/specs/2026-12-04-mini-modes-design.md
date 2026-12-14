# Mini modes — tray, floating mini window, KDE taskbar widget (Plan 7)

**Why:** the owner wants SiliconFan out of the way but still glanceable. They asked for all three ways at once: plain minimize with a tray icon, a small always-on-top window with live graphs, and graphs right in the Plasma taskbar.

**Goals**
- **Tray icon:**
  - It's always there while the app runs.
  - Closing the window can leave SiliconFan running in the tray. This is a setting, on by default.
  - The tray menu has Open, Mini window, Fan Auto/Custom, and Quit.
- **Floating mini window:**
  - About 340×150, glass (the same KWin blur as the main window), stays on top, and can be dragged.
  - It shows three rows, each a number plus a small live graph:
    1. Fan rpm.
    2. CPU die (hottest) °C, falling back to Hottest sensor.
    3. Whole-system W.
  - A dot shows who drives the fan (Apple or SiliconFan).
- **KDE taskbar widget:**
  - A Plasma 6 plasmoid with small live bars for fan, temperature and power.
  - Its tooltip gives the numbers and who's in control, and clicking it opens the app.
- **Minimize goes to:** a setting with two choices, Taskbar (normal minimize) or Mini window.

**Non-goals**
- Fan control from the taskbar widget. It's read-only; the tray menu and the app handle control.
- macOS. Plan 5 will use a menu-bar item.

**Anti-goals**
- Any of these costing noticeable CPU. Budget: the mini window ≤ 1.5 % of a core; the widget ~0.
- Gradients. They're flat colours, per the owner's no-gradient rule. This replaces the original spec's "cool→hot gradient" bars with flat colours chosen by level.

## Approaches
- **Widget data path:**
  - **(a) The daemon offers a read-only D-Bus method on the system bus; the widget polls it once a second.** Picked: the original spec already chose "read-only D-Bus for the widget", and Plasma's `org.kde.plasma.workspace.dbus` QML module (installed here) can call it with no helper process.
  - (b) The widget runs `siliconfanctl` every second. Rejected: it spawns a process per second.
  - (c) The widget opens the daemon's Unix socket. Rejected: QML can't open Unix sockets without a C++ plugin.
- **Mini window:**
  - **(a) A second Tauri window loading the same UI in mini mode.** Picked: it reuses the store, the charts and the glass.
  - (b) A separate tiny app. Rejected: duplicates everything.
- **Tray:**
  - **Tauri's built-in tray.** Picked: on KDE it shows up through `libappindicator-gtk3`, which is installed.

## Design

### Tray (app, Rust)
- **Icon:** the app icon.
- **Tooltip:** `Fan 5 791 rpm · CPU 56 °C · SiliconFan in control`, refreshed from the metrics stream.
- **Menu:**
  - **Open SiliconFan**
  - **Mini window**
  - **Fan:** Auto / Custom, as radio items. They're disabled when the user can't write.
  - **Quit.**
- **Closing the main window:** with "Keep running in the tray" on, the window hides instead of quitting. The recording-confirm on quit stays.
- **Quit is the only real exit.** The daemon keeps running regardless: it's a system service.

### Floating mini window (app)
- **Window:** label `mini`, loading `index.html#mini`.
  - Undecorated, transparent, always on top, not shown in the taskbar, not resizable.
  - It gets the same `glass::enable` treatment.
- **Contents:**
  - Three rows, each a label, a number and a 60-second sparkline.
  - The status dot.
  - Dragging anywhere moves the window; double-clicking opens the main window and hides the mini one.
- **Remembered:** the window's position.
- **Ways to open it:**
  - A toolbar button.
  - The tray menu.
  - Minimizing the main window when "Minimize goes to: Mini window" is set. Rust watches the main window for minimize, then hides it and shows the mini window.
- **Data:** it receives the same `metrics` / `service` events, since events go to every window. While the main window is hidden, its charts don't draw, as already designed.

### KDE taskbar widget
- **Daemon D-Bus (system bus):**
  - Service `io.github.mocodesheavy.SiliconFan1`, object `/io/github/mocodesheavy/SiliconFan1`.
  - Method `Snapshot() -> a{sv}`. It returns `fan_rpm`, `fan_max`, `cpu_die`, `temp_max`, `power_system` and `controlling` (bool); keys are present only when known.
  - Read-only, so a D-Bus policy file lets any user call `Snapshot`. Nothing else is exposed.
- **Plasmoid** (`widget-kde/`, id `io.github.mocodesheavy.siliconfan`):
  - **Compact view:** three thin vertical bars (fan, temperature, power), scaled 0–max, in flat colours by level. Next to them is the temperature in °C, when the panel is wide enough.
  - **Tooltip:** all the numbers and who's in control.
  - **Click:** runs `siliconfan`. If the app is already running it reopens it, single-instance.
  - **Polling:** once a second. When the service is missing, the widget shows a grey "–".
- **Install:** `kpackagetool6 --global -i/-u widget-kde`, done by `install.sh`. It's removed by `uninstall.sh`.

### Single instance
- Running `siliconfan` again shows the existing window instead of starting a second app, through Tauri's single-instance plugin. The widget, the tray and the launcher all rely on this.

## Left to the builder
- Exact sizes, colours and level thresholds for the bars.
- The tray icon variant.
- How the mini window's position is persisted: localStorage or the Tauri window-state plugin.
