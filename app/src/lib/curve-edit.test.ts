import { describe, expect, it } from "vitest";
import { appleCurve, addPoint, movePoint, removePoint, validateDraft } from "./curve-edit";
import type { Config } from "./ipc";

const R: [number, number] = [1200, 7200];

describe("curve editing", () => {
  it("add_keeps_sorted", () => {
    expect(addPoint([[10, 2000], [30, 5000]], 20, 3000, R)).toEqual([[10, 2000], [20, 3000], [30, 5000]]);
    expect(addPoint([], 5, 9000, R)).toEqual([[5, 7200]]);
  });
  it("move_clamps_between_neighbours_and_to_fan_range", () => {
    const p: [number, number][] = [[10, 2000], [20, 3000], [30, 5000]];
    expect(movePoint(p, 1, 45, 100, R)).toEqual([[10, 2000], [30, 1200], [30, 5000]]);
    expect(movePoint(p, 1, 2, 8000, R)).toEqual([[10, 2000], [10, 7200], [30, 5000]]);
    expect(movePoint(p, 0, -5, 2500, R)).toEqual([[-5, 2500], [20, 3000], [30, 5000]]);
  });
  it("cannot_remove_last_point", () => {
    expect(removePoint([[1, 2000]], 0)).toEqual([[1, 2000]]);
    expect(removePoint([[1, 2000], [2, 3000]], 0)).toEqual([[2, 3000]]);
  });
});

const cfg = (): Config => ({
  mode: "custom", poll_ms: 1000, down_delay_s: 10, history_len: 3600,
  rewrite_threshold_rpm: 50,
  curves: [{ name: "a", input: "x", points: [[1, 2000]], enabled: true }, { name: "b", input: "y", points: [[1, 2000]], enabled: true }],
});

describe("validateDraft", () => {
  it("accepts defaults", () => expect(validateDraft(cfg())).toBeNull());
  it("validate_rejects_duplicate_names", () => {
    const c = cfg(); c.curves[1].name = " a ";
    expect(validateDraft(c)).toMatch(/unique/);
  });
  it("rejects blank names, empty curves and out-of-range numbers", () => {
    let c = cfg(); c.curves[0].name = "  "; expect(validateDraft(c)).toMatch(/name/);
    c = cfg(); c.curves[0].points = []; expect(validateDraft(c)).toMatch(/no points/);
    c = cfg(); c.down_delay_s = 121; expect(validateDraft(c)).toMatch(/down_delay_s/);
    c = cfg(); c.poll_ms = 50; expect(validateDraft(c)).toMatch(/poll_ms/);
  });
});

describe("appleCurve", () => {
  const s = (pairs: [number, number][]) => ({ t: pairs.map((p) => p[0]), v: pairs.map((p) => p[1]) });

  it("pairs the input with Apple's target, one dot per whole unit (median)", () => {
    const input = s([[1, 50.2], [2, 50.4], [3, 50.6], [4, 60.1]]);
    const target = s([[1, 1200], [2, 1400], [3, 3000], [4, 2500]]);
    expect(appleCurve(input, target, s([]))).toEqual([[50, 1400], [60, 2500]]);
  });

  it("skips seconds SiliconFan was in control (the target was ours, not Apple's)", () => {
    const input = s([[1, 50], [2, 70], [3, 71]]);
    const target = s([[1, 0], [2, 5000], [3, 3000]]);
    const controlling = s([[1, 0], [2, 1], [3, 0]]);
    expect(appleCurve(input, target, controlling)).toEqual([[50, 0], [71, 3000]]);
  });

  it("ignores seconds missing either reading", () => {
    expect(appleCurve(s([[1, 50]]), s([[2, 1200]]), s([]))).toEqual([]);
  });
});
