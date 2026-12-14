import { describe, expect, it } from "vitest";
import { aneLine, gpuLine, jobsPerSecond, stripBars } from "./accel";

describe("stripBars", () => {
  it("left-pads short history with 0", () => expect(stripBars([5, 10], 4)).toEqual([0, 0, 5, 10]));
  it("keeps the newest n", () => expect(stripBars([1, 2, 3, 4, 5], 3)).toEqual([3, 4, 5]));
  it("clamps to 0–100", () => expect(stripBars([-3, 140, 50], 3)).toEqual([0, 100, 50]));
  it("defaults to 30 bars", () => expect(stripBars([]).length).toBe(30));
});

describe("gpuLine", () => {
  it("cores, temperature, power", () => expect(gpuLine(10, 47.2, 2.14)).toBe("10-core · 47 °C · 2.1 W"));
  it("gpuLine_partial: shows only what exists", () => {
    expect(gpuLine(10, undefined, 2.1)).toBe("10-core · 2.1 W");
    expect(gpuLine(null, 51)).toBe("51 °C");
    expect(gpuLine()).toBe("");
  });
});

describe("aneLine", () => {
  it("with jobs per second", () => expect(aneLine(16, 15.8, 3)).toBe("16-core · 15.8 TOPS · 3 jobs/s"));
  it("without", () => expect(aneLine(16, 15.8)).toBe("16-core · 15.8 TOPS"));
  it("one job/s is singular", () => expect(aneLine(16, 15.8, 1.2)).toBe("16-core · 15.8 TOPS · 1 job/s"));
});

describe("jobsPerSecond", () => {
  it("delta of the last two samples over their time gap", () => expect(jobsPerSecond({ t: [10, 11, 13], v: [100, 104, 110] })).toBe(3));
  it("undefined with fewer than two samples", () => expect(jobsPerSecond({ t: [1], v: [5] })).toBeUndefined());
  it("a counter reset gives undefined, never negative", () => expect(jobsPerSecond({ t: [1, 2], v: [50, 3] })).toBeUndefined());
});
