import { fmtNum } from "./format";

/** The newest `n` values as bar heights (0–100), left-padded with 0 so the strip is always full. */
export function stripBars(v: number[], n = 30): number[] {
  const last = v.slice(-n).map((x) => Math.max(0, Math.min(100, x)));
  return [...Array(n - last.length).fill(0), ...last];
}

/** "10-core · 47 °C · 2.1 W", with only the parts that exist. */
export function gpuLine(cores?: number | null, tempC?: number, powerW?: number): string {
  const parts = [];
  if (cores) parts.push(`${cores}-core`);
  if (tempC !== undefined) parts.push(`${Math.round(tempC)} °C`);
  if (powerW !== undefined) parts.push(fmtNum(powerW, "watt"));
  return parts.join(" · ");
}

/** "16-core · 15.8 TOPS · 3 jobs/s". */
export function aneLine(cores: number, tops: number, jobsPerS?: number): string {
  const s = `${cores}-core · ${tops} TOPS`;
  if (jobsPerS === undefined) return s;
  const n = Math.round(jobsPerS);
  return `${s} · ${n} ${n === 1 ? "job" : "jobs"}/s`;
}

/** Rate of a cumulative counter from its last two samples; undefined when unknown or reset. */
export function jobsPerSecond(s: { t: number[]; v: number[] }): number | undefined {
  const n = s.v.length;
  if (n < 2) return undefined;
  const dv = s.v[n - 1] - s.v[n - 2], dt = s.t[n - 1] - s.t[n - 2];
  return dv >= 0 && dt > 0 ? dv / dt : undefined;
}
