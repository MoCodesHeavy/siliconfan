export type ThemeSetting = "system" | "light" | "dark";

/** Applies `light` to <html> from the setting (system follows prefers-color-scheme). */
export function applyTheme(setting: ThemeSetting = (localStorage.getItem("sf.theme") as ThemeSetting) ?? "system") {
  const light = setting === "light" || (setting === "system" && matchMedia("(prefers-color-scheme: light)").matches);
  document.documentElement.classList.toggle("light", light);
}

export function watchSystemTheme() {
  matchMedia("(prefers-color-scheme: light)").addEventListener("change", () => applyTheme());
}

export type GlassSetting = "clear" | "tinted";

/** Clear (see-through glass) or Tinted (more opaque, for busy or bright wallpapers), like iOS 26. */
export function glassSetting(): GlassSetting {
  const v = localStorage.getItem("sf.glass");
  return v === "tinted" || v === "reduced" ? "tinted" : "clear"; // "auto"/"reduced" from older versions
}

/** How opaque the backing behind the whole window is, 0–100 % (0: the desktop shows between the
 *  cards, as before). For reading over a busy window behind, e.g. a terminal. */
export function glassOpacity(): number {
  const n = Number(localStorage.getItem("sf.glassOpacity") ?? 0);
  return Number.isFinite(n) ? Math.min(100, Math.max(0, Math.round(n))) : 0;
}

export function applyGlass() {
  document.documentElement.classList.toggle("tinted", glassSetting() === "tinted");
  document.documentElement.style.setProperty("--backdrop-alpha", String(glassOpacity() / 100));
}

/** Glass changed in another window (Settings in the main window, seen by the mini one). */
export function watchGlass() {
  addEventListener("storage", (e) => { if (e.key?.startsWith("sf.glass")) applyGlass(); });
}

/** See-through window only when the desktop is blurred behind it (KWin, macOS glass); else solid. */
export function applySeeThrough(backend: string) {
  document.documentElement.classList.toggle("see-through", backend === "kde-blur" || backend === "macos-glass");
}
