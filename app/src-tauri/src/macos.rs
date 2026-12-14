//! macOS-only app glue: Liquid Glass behind the windows, the Dock icon only while a window is
//! shown, the menu bar's real appearance, and this app's CPU use (itself plus its WebKit helpers).
use tauri::{AppHandle, Manager, Runtime, WebviewWindow};
use window_vibrancy::{apply_liquid_glass, apply_vibrancy, clear_liquid_glass, LiquidGlassOptions, NSGlassEffectViewStyle, NSVisualEffectMaterial, NSVisualEffectState};

/// The UI's Glass setting: "clear" → Apple's clear glass, "tinted" → regular (frosted) glass.
pub fn glass_style(setting: &str) -> NSGlassEffectViewStyle {
    if setting == "tinted" {
        NSGlassEffectViewStyle::Regular
    } else {
        NSGlassEffectViewStyle::Clear
    }
}

/// Liquid Glass on macOS 26+, else `NSVisualEffectView`. "macos-glass" (see-through) or "none".
/// Must run on the main thread.
pub fn glass_on<R: Runtime>(w: &WebviewWindow<R>, setting: &str) -> String {
    let _ = clear_liquid_glass(w);
    match apply_liquid_glass(w, LiquidGlassOptions::new(glass_style(setting))) {
        Ok(()) => "macos-glass".into(),
        Err(e) => match apply_vibrancy(w, NSVisualEffectMaterial::HudWindow, Some(NSVisualEffectState::FollowsWindowActiveState), None) {
            Ok(()) => "macos-glass".into(),
            Err(e2) => {
                eprintln!("siliconfan: no glass behind the {} window ({e}; {e2}); solid background", w.label());
                "none".into()
            }
        },
    }
}

/// Re-applies the glass with the UI's Clear/Tinted setting to every window.
pub fn set_glass_style<R: Runtime>(app: &AppHandle<R>, setting: String) {
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        for w in h.webview_windows().values() {
            glass_on(w, &setting);
        }
    });
}

/// Should the app show in the Dock? Only while one of its windows is visible.
pub fn wants_dock(visible: &[bool]) -> bool {
    visible.iter().any(|v| *v)
}

/// Dock icon while a window is shown (`Regular`), menu bar only otherwise (`Accessory`).
pub fn sync_dock<R: Runtime>(app: &AppHandle<R>) {
    let vis: Vec<bool> = app.webview_windows().values().map(|w| w.is_visible().unwrap_or(false)).collect();
    let policy = if wants_dock(&vis) { tauri::ActivationPolicy::Regular } else { tauri::ActivationPolicy::Accessory };
    let _ = app.set_activation_policy(policy);
}

/// [`sync_dock`] a moment later: the UI hides windows from JavaScript, and a window that is
/// being hidden still reports visible while it loses focus.
pub fn sync_dock_soon<R: Runtime>(app: &AppHandle<R>) {
    let h = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        let h2 = h.clone();
        let _ = h.run_on_main_thread(move || sync_dock(&h2));
    });
}

/// Is the menu bar behind our status item dark? Asks the status item's button for its
/// effective appearance (on macOS 26+ that follows the wallpaper behind the clear menu bar).
/// Falls back to the system Dark setting.
pub fn menu_bar_is_dark(icon: &tauri::tray::TrayIcon) -> bool {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua};
    use objc2_foundation::NSArray;
    let r = icon.with_inner_tray_icon(|t| {
        let mtm = MainThreadMarker::new()?;
        let item = t.ns_status_item()?;
        let button = item.button(mtm)?;
        let ap = button.effectiveAppearance();
        let names = NSArray::from_slice(unsafe { &[NSAppearanceNameAqua, NSAppearanceNameDarkAqua] });
        let best = ap.bestMatchFromAppearancesWithNames(&names)?;
        Some(&*best == unsafe { NSAppearanceNameDarkAqua })
    });
    r.ok().flatten().unwrap_or_else(system_dark)
}

/// The menu-bar item as `[bar] value` pairs in one attributed title, so each bar sits right
/// before its own number and the text keeps the menu bar's font and colour (`labelColor`
/// follows the bar's light/dark look). Bars are `BAR_W × BAR_H` RGBA at 2×.
pub fn set_status_items(icon: &tauri::tray::TrayIcon, parts: Vec<(crate::menubar::BarsImage, String)>) {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{AllocAnyThread, MainThreadMarker};
    use objc2_app_kit::{
        NSAttributedStringAttachmentConveniences, NSBitmapImageRep, NSColor, NSDeviceRGBColorSpace, NSFont, NSFontAttributeName,
        NSForegroundColorAttributeName, NSImage, NSTextAttachment,
    };
    use objc2_core_foundation::{CGPoint, CGRect, CGSize};
    use objc2_foundation::{NSAttributedString, NSDictionary, NSMutableAttributedString, NSSize, NSString};

    let _ = icon.with_inner_tray_icon(move |t| {
        let mtm = MainThreadMarker::new()?;
        let button = t.ns_status_item()?.button(mtm)?;
        // The menu bar's size, with fixed-width digits: "6.4 W" → "8.1 W" keeps the item's width,
        // so AppKit redraws it without relaying out the menu bar (test 9).
        let size = NSFont::menuBarFontOfSize(0.0).pointSize();
        let font = NSFont::monospacedDigitSystemFontOfSize_weight(size, unsafe { objc2_app_kit::NSFontWeightRegular });
        let cap = font.capHeight();
        let keys = unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
        let vals: [Retained<AnyObject>; 2] = [Retained::into_super(Retained::into_super(font)), Retained::into_super(Retained::into_super(NSColor::labelColor()))];
        let attrs = NSDictionary::from_retained_objects(&keys, &vals);
        let out = NSMutableAttributedString::new();
        for (i, (img, text)) in parts.iter().enumerate() {
            let (w, h) = (img.width as isize, img.height as isize);
            let rep = unsafe {
                NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                    NSBitmapImageRep::alloc(), std::ptr::null_mut(), w, h, 8, 4, true, false, NSDeviceRGBColorSpace, w * 4, 32,
                )
            }?;
            let data = rep.bitmapData();
            if data.is_null() {
                return None;
            }
            // AppKit bitmaps are premultiplied.
            let dst = unsafe { std::slice::from_raw_parts_mut(data, img.rgba.len()) };
            for (d, p) in dst.chunks_exact_mut(4).zip(img.rgba.chunks_exact(4)) {
                let a = p[3] as u16;
                d.copy_from_slice(&[(p[0] as u16 * a / 255) as u8, (p[1] as u16 * a / 255) as u8, (p[2] as u16 * a / 255) as u8, p[3]]);
            }
            let size = NSSize::new(img.width as f64 / 2.0, img.height as f64 / 2.0);
            rep.setSize(size);
            let image = NSImage::initWithSize(NSImage::alloc(), size);
            image.addRepresentation(&rep);
            let att = NSTextAttachment::new();
            att.setImage(Some(&image));
            // Centred on the capitals of the numbers beside it.
            att.setBounds(CGRect::new(CGPoint::new(0.0, (cap - size.height) / 2.0), CGSize::new(size.width, size.height)));
            if i > 0 {
                let gap = unsafe { NSAttributedString::new_with_attributes(&NSString::from_str("   "), &attrs) };
                out.appendAttributedString(&gap);
            }
            out.appendAttributedString(&NSAttributedString::attributedStringWithAttachment(&att));
            let value = unsafe { NSAttributedString::new_with_attributes(&NSString::from_str(&format!(" {text}")), &attrs) };
            out.appendAttributedString(&value);
        }
        button.setAttributedTitle(&out);
        fit_click_area(&button);
        Some(())
    });
}

/// `AppleInterfaceStyle` = "Dark" in the global preferences.
fn system_dark() -> bool {
    std::process::Command::new("defaults")
        .args(["read", "-g", "AppleInterfaceStyle"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "Dark")
        .unwrap_or(true)
}

// ------------------------------------------------------------------ CPU use

#[repr(C)]
#[derive(Default)]
struct RusageInfoV0 {
    ri_uuid: [u8; 16],
    ri_user_time: u64,
    ri_system_time: u64,
    ri_pkg_idle_wkups: u64,
    ri_interrupt_wkups: u64,
    ri_pageins: u64,
    ri_wired_size: u64,
    ri_resident_size: u64,
    ri_phys_footprint: u64,
    ri_proc_start_abstime: u64,
    ri_proc_exit_abstime: u64,
}

#[repr(C)]
#[derive(Default)]
struct MachTimebase {
    numer: u32,
    denom: u32,
}

extern "C" {
    fn proc_listallpids(buf: *mut i32, size: i32) -> i32;
    fn proc_pid_rusage(pid: i32, flavor: i32, info: *mut RusageInfoV0) -> i32;
    fn responsibility_get_pid_responsible_for_pid(pid: i32) -> i32;
    fn mach_timebase_info(info: *mut MachTimebase) -> i32;
}

/// Processes counted as this app: itself and those macOS holds it responsible for (its WebKit
/// content, GPU and networking helpers, which launchd starts, so they aren't its children).
pub fn app_pids(me: i32) -> Vec<i32> {
    let mut buf = vec![0i32; 8192];
    let n = unsafe { proc_listallpids(buf.as_mut_ptr(), (buf.len() * 4) as i32) };
    buf.truncate(n.max(0) as usize);
    buf.into_iter().filter(|&p| p == me || (p > 0 && unsafe { responsibility_get_pid_responsible_for_pid(p) } == me)).collect()
}

/// Total CPU time of [`app_pids`], in nanoseconds.
pub fn tree_cpu_ns(me: i32) -> u64 {
    let mut tb = MachTimebase::default();
    unsafe { mach_timebase_info(&mut tb) };
    let (num, den) = if tb.denom == 0 { (1, 1) } else { (tb.numer as u64, tb.denom as u64) };
    app_pids(me)
        .into_iter()
        .map(|p| {
            let mut ri = RusageInfoV0::default();
            if unsafe { proc_pid_rusage(p, 0, &mut ri) } == 0 {
                // rusage times are Mach absolute time units (41.67 ns on Apple silicon).
                (ri.ri_user_time + ri.ri_system_time) * num / den
            } else {
                0
            }
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_only_with_a_visible_window() {
        assert!(!wants_dock(&[]));
        assert!(!wants_dock(&[false, false]));
        assert!(wants_dock(&[false, true]));
    }

    #[test]
    fn glass_setting_maps_to_apple_style() {
        assert!(matches!(glass_style("clear"), NSGlassEffectViewStyle::Clear));
        assert!(matches!(glass_style("tinted"), NSGlassEffectViewStyle::Regular));
    }

    #[test]
    fn own_cpu_time_counts() {
        let me = std::process::id() as i32;
        assert!(app_pids(me).contains(&me));
        let t0 = tree_cpu_ns(me);
        let mut x = 0u64;
        for i in 0..30_000_000u64 {
            x = x.wrapping_mul(31).wrapping_add(i);
        }
        std::hint::black_box(x);
        assert!(tree_cpu_ns(me) > t0);
    }
}

/// tray-icon catches clicks with a view over the status-item button, sized only by its own
/// setters (set_title/set_tooltip/set_icon: `update_dimensions`). Our title bypasses them, so the
/// view is sized here, or clicks miss it and the menu never opens (seen 2026-12-05).
fn fit_click_area(button: &objc2_app_kit::NSStatusBarButton) {
    let frame = button.frame();
    for v in button.subviews().iter() {
        let f = v.frame();
        if f.size.width != frame.size.width || f.size.height != frame.size.height || f.origin.x != frame.origin.x || f.origin.y != frame.origin.y {
            v.setFrame(frame);
        }
    }
}

/// Every tick: the button can resize after a title change (AppKit lays it out lazily).
pub fn sync_click_area(icon: &tauri::tray::TrayIcon) {
    let _ = icon.with_inner_tray_icon(|t| {
        let mtm = objc2::MainThreadMarker::new()?;
        let button = t.ns_status_item()?.button(mtm)?;
        fit_click_area(&button);
        Some(())
    });
}
