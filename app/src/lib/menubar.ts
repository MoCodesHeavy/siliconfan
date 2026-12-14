import type { MetricInfo } from "./ipc";

/** Built-in menu-bar items (the app shell computes them like the tray readout). */
export const BUILTIN: Record<string, string> = {
  "@temp": "CPU temperature",
  "@fan": "Fan",
  "@power": "System power",
};

export const DEFAULT_ITEMS = ["@temp", "@fan", "@power"];

/** What the macOS menu bar shows, in order: built-ins or sensor ids. */
export function menubarItems(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem("sf.menubar") ?? "null");
    if (Array.isArray(v) && v.length && v.every((x) => typeof x === "string")) return v;
  } catch {
    /* junk: defaults */
  }
  return [...DEFAULT_ITEMS];
}

export function saveMenubarItems(items: string[]) {
  localStorage.setItem("sf.menubar", JSON.stringify(items));
}

export function addItem(items: string[], id: string): string[] {
  return items.includes(id) ? items : [...items, id];
}

export function removeItem(items: string[], i: number): string[] {
  return items.filter((_, k) => k !== i);
}

/** Moves item `i` by `by` places (−1 left, +1 right), staying inside the list. */
export function moveItem(items: string[], i: number, by: number): string[] {
  const j = i + by;
  if (j < 0 || j >= items.length) return items;
  const v = [...items];
  [v[i], v[j]] = [v[j], v[i]];
  return v;
}

/** Sensors whose label or id contains `q` (case ignored), not already chosen; none for "". */
export function matches(all: MetricInfo[], q: string, chosen: string[], limit = 8): MetricInfo[] {
  const s = q.trim().toLowerCase();
  if (!s) return [];
  return all.filter((m) => !chosen.includes(m.id) && (m.label.toLowerCase().includes(s) || m.id.toLowerCase().includes(s))).slice(0, limit);
}
