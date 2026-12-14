import type { Config } from "./ipc";

export type Pt = [number, number];
const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

/** Inserts a point, keeping x order; rpm is clamped to the fan's range. */
export function addPoint(points: Pt[], x: number, y: number, yRange: [number, number]): Pt[] {
  return [...points, [x, clamp(y, ...yRange)] as Pt].sort((a, b) => a[0] - b[0]);
}

/** Moves point i; x stays between its neighbours (order never changes), rpm within range. */
export function movePoint(points: Pt[], i: number, x: number, y: number, yRange: [number, number]): Pt[] {
  const lo = i > 0 ? points[i - 1][0] : -Infinity;
  const hi = i < points.length - 1 ? points[i + 1][0] : Infinity;
  return points.map((p, k) => (k === i ? [clamp(x, lo, hi), clamp(y, ...yRange)] : p));
}

/** Removes point i, but a curve always keeps at least one point. */
export function removePoint(points: Pt[], i: number): Pt[] {
  return points.length <= 1 ? points : points.filter((_, k) => k !== i);
}

const RANGES: [keyof Config, number, number][] = [
  ["poll_ms", 100, 5000],
  ["down_delay_s", 0, 120],
  ["rewrite_threshold_rpm", 10, 500],
];
export const RANGE = Object.fromEntries(RANGES.map(([k, lo, hi]) => [k, [lo, hi]])) as Record<string, [number, number]>;

/** Mirrors Rust `Config::validate` so mistakes show before Apply. */
export function validateDraft(c: Config): string | null {
  for (const [k, lo, hi] of RANGES) {
    const v = c[k] as number;
    if (!Number.isFinite(v) || v < lo || v > hi) return `${k} must be between ${lo} and ${hi}`;
  }
  const names = new Set<string>();
  for (const cv of c.curves) {
    const n = cv.name.trim();
    if (!n) return "every curve needs a name";
    if (names.has(n)) return `curve names must be unique ('${n}' appears twice)`;
    names.add(n);
    if (!cv.points.length) return `curve '${n}' has no points`;
    if (cv.points.some(([x, y]) => !Number.isFinite(x) || !Number.isFinite(y))) return `curve '${n}' has a non-finite point`;
  }
  return null;
}

type Series = { t: number[]; v: number[] };

/**
 * Apple's own curve as observed: for each second Apple drove the fan (`controlling` is not 1),
 * the curve's input against Apple's target, one dot per whole input unit (median rpm).
 */
export function appleCurve(input: Series, target: Series, controlling: Series): Pt[] {
  const byT = (s: Series) => new Map(s.t.map((t, i) => [t, s.v[i]]));
  const tgt = byT(target), ctl = byT(controlling);
  const bins = new Map<number, number[]>();
  input.t.forEach((t, i) => {
    const y = tgt.get(t);
    if (y === undefined || ctl.get(t) === 1) return;
    const x = Math.floor(input.v[i]);
    bins.set(x, [...(bins.get(x) ?? []), y]);
  });
  const median = (ys: number[]) => [...ys].sort((a, b) => a - b)[Math.floor((ys.length - 1) / 2)];
  return [...bins].sort((a, b) => a[0] - b[0]).map(([x, ys]) => [x, median(ys)] as Pt);
}
