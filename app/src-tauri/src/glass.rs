//! Real glass on Wayland: asks the compositor to blur the desktop behind the window. Uses the
//! standard `ext_background_effect_v1` (KWin 6.8+), else KDE's older `org_kde_kwin_blur` (+ a
//! little extra colour through `org_kde_kwin_contrast`, like Plasma's panel). Anything else
//! (X11, no blur support, the blur effect off) reports an error and the UI uses a solid colour.
use gtk::glib::translate::{FromGlib, ToGlibPtr};
use gtk::prelude::*;
use wayland_backend::client::{Backend, ObjectId};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{wl_compositor::WlCompositor, wl_region::WlRegion, wl_registry::WlRegistry, wl_surface::WlSurface};
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1, ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1,
};
use wayland_client::{delegate_noop, Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols_plasma::blur::client::{org_kde_kwin_blur::OrgKdeKwinBlur, org_kde_kwin_blur_manager::OrgKdeKwinBlurManager};
use wayland_protocols_plasma::contrast::client::{
    org_kde_kwin_contrast::OrgKdeKwinContrast, org_kde_kwin_contrast_manager::OrgKdeKwinContrastManager,
};

struct State;
impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &WlRegistry, _: <WlRegistry as Proxy>::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
delegate_noop!(State: ignore OrgKdeKwinBlurManager);
delegate_noop!(State: ignore ExtBackgroundEffectManagerV1);
delegate_noop!(State: ignore ExtBackgroundEffectSurfaceV1);
delegate_noop!(State: WlCompositor);
delegate_noop!(State: WlRegion);
delegate_noop!(State: ignore OrgKdeKwinBlur);
delegate_noop!(State: ignore OrgKdeKwinContrastManager);
delegate_noop!(State: ignore OrgKdeKwinContrast);

/// Kept for the life of the app: dropping these would end the blur.
#[allow(dead_code)]
struct Glass {
    conn: Connection,
    ext: Option<ExtBackgroundEffectSurfaceV1>,
    kde: Option<(OrgKdeKwinBlur, Option<OrgKdeKwinContrast>)>,
}

/// Which surface of each window already has its blur request. GTK replaces a window's
/// wl_surface on every hide/show (possibly at the same address), so the request is repeated
/// after each unmap, never twice on one live surface (that is a protocol error).
#[derive(Default)]
struct Seen(std::collections::HashMap<String, usize>);

impl Seen {
    fn should_request(&mut self, window: &str, surface: usize) -> bool {
        self.0.insert(window.to_string(), surface) != Some(surface)
    }

    fn unmapped(&mut self, window: &str) {
        self.0.remove(window);
    }
}

/// The window was hidden: its next surface needs a fresh request.
pub fn unmapped(window: &str) {
    SEEN.with(|s| s.borrow_mut().unmapped(window));
}

thread_local! {
    static SEEN: std::cell::RefCell<Seen> = std::cell::RefCell::new(Seen::default());
}

/// Turns on KWin blur behind `window`'s current surface (once per surface; again after a hide/show
/// gives it a new one). Must run on the GTK main thread after the window is realized.
pub fn enable(label: &str, window: &gtk::ApplicationWindow) -> Result<(), String> {
    let gdk_window = window.window().ok_or("window not realized")?;
    let display = gdk_window.display();
    // Only Wayland displays have a wl_display; calling gdkwayland on X11 would crash.
    let wayland_type = unsafe { gtk::glib::Type::from_glib(gdk_wayland_sys::gdk_wayland_display_get_type()) };
    if !display.type_().is_a(wayland_type) {
        return Err("not a Wayland session".into());
    }
    let (display_ptr, surface_ptr) = unsafe {
        let d: *mut gtk::gdk::ffi::GdkDisplay = display.to_glib_none().0;
        let w: *mut gtk::gdk::ffi::GdkWindow = gdk_window.to_glib_none().0;
        (
            gdk_wayland_sys::gdk_wayland_display_get_wl_display(d.cast()),
            gdk_wayland_sys::gdk_wayland_window_get_wl_surface(w.cast()),
        )
    };
    if display_ptr.is_null() || surface_ptr.is_null() {
        return Err("no Wayland surface".into());
    }
    if !SEEN.with(|s| s.borrow_mut().should_request(label, surface_ptr as usize)) {
        return Ok(()); // this surface already has it
    }
    let conn = Connection::from_backend(unsafe { Backend::from_foreign_display(display_ptr.cast()) });
    let surface_id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface_ptr.cast()) }.map_err(|e| e.to_string())?;
    let surface = WlSurface::from_id(&conn, surface_id).map_err(|e| e.to_string())?;

    let (globals, mut queue) = registry_queue_init::<State>(&conn).map_err(|e| e.to_string())?;
    let qh = queue.handle();
    let mut glass = Glass { conn: conn.clone(), ext: None, kde: None };
    if let Ok(mgr) = globals.bind::<ExtBackgroundEffectManagerV1, _, _>(&qh, 1..=1, ()) {
        let compositor: WlCompositor = globals.bind(&qh, 1..=6, ()).map_err(|e| e.to_string())?;
        let region = compositor.create_region(&qh, ());
        region.add(0, 0, i32::MAX / 2, i32::MAX / 2); // the whole window (clipped to the surface)
        let effect = mgr.get_background_effect(&surface, &qh, ());
        effect.set_blur_region(Some(&region));
        region.destroy();
        glass.ext = Some(effect);
    } else if let Ok(mgr) = globals.bind::<OrgKdeKwinBlurManager, _, _>(&qh, 1..=1, ()) {
        let blur = mgr.create(&surface, &qh, ());
        blur.set_region(None); // the whole window
        blur.commit();
        // Vibrancy like Plasma's panel: the blurred desktop gets a little more colour.
        let contrast = globals.bind::<OrgKdeKwinContrastManager, _, _>(&qh, 1..=2, ()).ok().map(|m| {
            let c = m.create(&surface, &qh, ());
            c.set_region(None);
            c.set_contrast(1.0);
            c.set_intensity(1.0);
            c.set_saturation(1.7);
            c.commit();
            c
        });
        glass.kde = Some((blur, contrast));
    } else {
        return Err("the compositor offers no background blur (KWin blur effect off?)".into());
    }
    // Applied with the surface's next commit (GTK commits every frame).
    queue.roundtrip(&mut State).map_err(|e| e.to_string())?;
    Box::leak(Box::new(glass));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_once_per_surface() {
        let mut seen = Seen::default();
        assert!(seen.should_request("main", 0x1000));
        assert!(!seen.should_request("main", 0x1000)); // same live surface: a 2nd request is a protocol error
        assert!(seen.should_request("main", 0x2000)); // GTK made a new surface
        assert!(seen.should_request("mini", 0x2000)); // windows are tracked apart
    }

    #[test]
    fn new_surface_at_a_reused_address_still_gets_glass() {
        let mut seen = Seen::default();
        assert!(seen.should_request("main", 0x1000));
        seen.unmapped("main"); // hide: GTK destroyed that surface
        assert!(seen.should_request("main", 0x1000)); // show: new surface, same address
    }
}
