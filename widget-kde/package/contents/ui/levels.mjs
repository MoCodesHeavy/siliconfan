// Bar levels for the SiliconFan taskbar widget. Shared with the app's tests (Vitest).

/** 0–1 of `max`, clamped; 0 when the value is unknown. */
export function fraction(v, max) {
  if (v === undefined || v === null || !isFinite(v) || !(max > 0)) return 0;
  return Math.max(0, Math.min(1, v / max));
}

/** Flat colours, no gradients: cool, warm, hot (the Mac menu bar's green, orange, red). */
export function tempColor(c) {
  if (c < 60) return "#6fe08a";
  if (c < 80) return "#ff9f43";
  return "#ff5a5a";
}

/** Thousands with a space: 3980 → "3 980". */
export function group(v) {
  return Math.round(v).toString().replace(/\B(?=(\d{3})+(?!\d))/g, " ");
}

const has = (v) => v !== undefined && v !== null && isFinite(v);

/** The Mac menu bar's default items, in its order: CPU temperature, fan, system power.
 *  Each is { text, f (bar fill 0–1), c (bar colour) }; "–" and an empty bar with no reading. */
export function items(snap, up) {
  // D-Bus doubles reach QML wrapped (no .toFixed): unwrap every field first.
  const s = {};
  if (up) for (const k of ["cpu_die", "temp_max", "fan_rpm", "fan_max", "power_system"]) if (snap[k] !== undefined && snap[k] !== null) s[k] = Number(snap[k]);
  const t = has(s.cpu_die) ? s.cpu_die : s.temp_max;
  return [
    { text: has(t) ? Math.round(t) + "°" : "–", f: fraction(t, 100), c: tempColor(has(t) ? t : 0) },
    { text: has(s.fan_rpm) ? group(s.fan_rpm) + " rpm" : "–", f: fraction(s.fan_rpm, s.fan_max), c: "#40e0c4" },
    { text: has(s.power_system) ? s.power_system.toFixed(1) + " W" : "–", f: fraction(s.power_system, 30), c: "#ffd060" },
  ];
}

/** Starts (or brings forward) the app detached from plasmashell, so the command returns at once:
 *  the widget's next click works, and the app survives a plasmashell restart. */
export function launchCommand() {
  return "setsid -f siliconfan >/dev/null 2>&1";
}
