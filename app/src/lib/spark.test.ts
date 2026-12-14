import { describe, expect, it } from "vitest";
import { sparkPoints } from "./spark";

describe("sparkPoints", () => {
  it("spark_scales_and_needs_two_points", () => {
    expect(sparkPoints([0, 10], 80, 20)).toBe("0,18 80,2");
    expect(sparkPoints([5], 80, 20)).toBe("");
  });
});
