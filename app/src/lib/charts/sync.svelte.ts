import type { Unit } from "../ipc";

export interface SeriesSpec {
  id: string;
  label: string;
  /** CSS custom property, e.g. "--pwr". */
  color: string;
  unit: Unit;
  fill?: boolean;
  dashed?: boolean;
}

/** The moment under the mouse, shared by every chart (linked hover). */
class Hover {
  t = $state<number | null>(null);
  x = $state(0);
  y = $state(0);
  /** Series visible in each chart, for the shared tooltip. */
  charts = $state<Record<string, SeriesSpec[]>>({});
}
export const hover = new Hover();

export const cssColor = (v: string) =>
  v.startsWith("--") ? getComputedStyle(document.documentElement).getPropertyValue(v).trim() || "#888" : v;
