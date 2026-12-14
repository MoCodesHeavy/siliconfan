# Real glass over the desktop (Linux/KDE) — short design

**Why:** the owner runs a live wallpaper and their own KWin SkyCube effect. They want the app to be "pure Apple Liquid Glass" over that desktop, with no painted gradient background.

**Goals**
- The window is see-through, and KDE blurs and saturates the live desktop behind it.
- Panels are clear glass: a flat translucent tint, a bright rim (specular edge), a hairline and a soft shadow.
- There is no gradient anywhere in the background.
- A **Clear / Tinted** setting, like iOS 26: Tinted is more opaque, for busy or bright wallpapers.

**Non-goals**
- Lens-style refraction of the desktop. No Linux API lets an app bend the desktop behind it.
- macOS. Plan 5 will use Apple's own glass view.

**Anti-goals**
- Unreadable text.
- CPU cost back near the 40 % seen in Plan 6a.

## Approaches
- **A (picked by the owner): ask KWin for blur.** The app uses KWin's own blur and contrast requests through the standard Wayland protocol `ext_background_effect_v1` (KWin 6.8 dropped the older `org_kde_kwin_blur`, which stays as a fallback for older Plasma). Text stays sharp, and KWin does the blurring on the GPU.
- **B: XWayland plus the `_KDE_NET_WM_BLUR_BEHIND_REGION` window property.** Rejected: text looks soft with display scaling, and XWayland is being phased out.
- **C: transparent with no blur.** Rejected: this is not glass, and text over a sharp wallpaper is hard to read.

## Design
- **Window:** `transparent: true` in `tauri.conf.json`.
- **Blur at startup (Rust, `app/src-tauri/src/glass.rs`, Linux only):**
  1. Take the GTK window's `wl_surface` and the app's `wl_display`, through gdkwayland.
  2. Bind `org_kde_kwin_blur_manager` and `org_kde_kwin_contrast_manager` on a separate event queue.
  3. Blur and contrast the whole surface, then commit.
- **Command `glass_backend`:** returns `"kde-blur"` or `"none"`. "none" covers no Wayland connection, no KWin, the blur effect being off, or any error.
- **Web UI:**
  - The `body` background is transparent while blur is on.
  - With no blur, the background is a flat solid colour, never a gradient, so text stays readable.
  - Panels drop `backdrop-filter`: there's nothing inside the window to blur any more, and dropping it saves CPU.
  - Sheets (dialogs) keep a strong tint so they stay readable over charts.
- **Settings:** Glass is Clear or Tinted, stored as `sf.glass` with values `clear` / `tinted`. The old Auto/Reduced choice and its CPU auto-check go away, because the in-app blur they guarded against is gone.
- **Safety and cost:** a failed blur request only falls back to the solid background. We check CPU use after building.

## Left to the builder
- Exact tint values.
- Contrast and saturation numbers. Plasma's panel defaults are a good starting point.
