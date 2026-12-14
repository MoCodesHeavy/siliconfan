import { describe, expect, it } from "vitest";
import { candidates, type Phase } from "./correlate";

const phases: Phase[] = [
  { kind: "idle", from: 0, to: 20 }, { kind: "cpu", from: 20, to: 50 }, { kind: "idle", from: 50, to: 65 },
  { kind: "gpu", from: 65, to: 95 }, { kind: "idle", from: 95, to: 110 }, { kind: "mem", from: 110, to: 140 },
];
const inPhase = (t: number, k: string) => phases.some((p) => p.kind === k && t >= p.from && t < p.to);
let seed = 7;
const noise = () => ((seed = (seed * 1664525 + 1013904223) >>> 0) / 2 ** 32) - 0.5;
const series = (f: (t: number) => number) => {
  const t = Array.from({ length: 140 }, (_, i) => i);
  return { t, v: t.map(f) };
};

describe("candidates", () => {
  it("cpu_power_key_found", () => {
    const c = candidates({
      PZ1C: series((t) => 2 + 10 * +inPhase(t, "cpu") + noise()),
      TZ2C: series((t) => 40 + 15 * +inPhase(t, "gpu") + noise()),
    }, phases);
    const got = c.map(({ key, kind, family, suggested }) => ({ key, kind, family, suggested })).sort((a, b) => a.key.localeCompare(b.key));
    expect(got).toEqual([
      { key: "PZ1C", kind: "cpu", family: "power", suggested: "CPU Power" },
      { key: "TZ2C", kind: "gpu", family: "temp", suggested: "GPU die (TZ2C)" },
    ]);
    expect(c.every((x) => x.r >= 0.6)).toBe(true);
  });

  it("dram_power_from_memory_phase", () => {
    const c = candidates({ PZ3M: series((t) => 1 + 3 * +inPhase(t, "mem") + 0.2 * noise()) }, phases);
    expect(c[0]).toMatchObject({ key: "PZ3M", kind: "mem", suggested: "DRAM Power" });
  });

  it("no_candidate_below_threshold", () => {
    expect(candidates({ PZ9X: series(() => 5 + 5 * noise()), TZ9X: series(() => 40 + noise()) }, phases)).toEqual([]);
  });

  it("ambiguous_key_is_dropped", () => {
    const both = series((t) => 1 + 5 * +(inPhase(t, "cpu") || inPhase(t, "mem")) + 0.1 * noise());
    expect(candidates({ PZ5B: both }, phases)).toEqual([]);
  });

  it("non_sensor_letters_skipped", () => {
    expect(candidates({ FZ1C: series((t) => 2 + 10 * +inPhase(t, "cpu")) }, phases)).toEqual([]);
  });
});
