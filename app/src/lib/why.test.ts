import { describe, expect, it } from "vitest";
import type { FanStatus } from "./ipc";
import { pillState, whyLine, winner } from "./why";

const base: FanStatus = {
  index: 0, mode: { mode: "apple" }, decision: { rpm: 1200, apple: 1200, per_curve: [] },
  apple_target: 1200, min: 1199, max: 7199, ramp_hold_s: null,
};
const up = { up: true };

describe("whyLine", () => {
  it("manual names the winning curve", () => {
    const f: FanStatus = {
      ...base, mode: { mode: "manual", rpm: 3000, apple_at_takeover: 1200 },
      decision: { rpm: 3000, apple: 0, per_curve: [["heatpipe", { state: "active", rpm: 3000 }], ["cpu", { state: "inactive" }]] },
    };
    expect(whyLine([f], { state: "controlling" }, up)).toBe("SiliconFan · heatpipe curve → 3 000 rpm");
  });
  it("manual while ramping down says how long it holds", () => {
    const f: FanStatus = {
      ...base, mode: { mode: "manual", rpm: 4500, apple_at_takeover: 0 }, ramp_hold_s: 6,
      decision: { rpm: 1200, apple: 0, per_curve: [["heatpipe", { state: "active", rpm: 1200 }]] },
    };
    expect(whyLine([f], { state: "controlling" }, up)).toBe("SiliconFan · holding 4 500 rpm, lowering in 6 s");
  });
  it("manual with a lost sensor says full fan", () => {
    const f: FanStatus = {
      ...base, mode: { mode: "manual", rpm: 7199, apple_at_takeover: 1200 },
      decision: { rpm: 7199, apple: 1200, per_curve: [["cpu", { state: "lost" }]] },
    };
    expect(whyLine([f], { state: "controlling" }, up)).toBe("SiliconFan · cpu sensor stopped reading → full fan");
  });
  it("apple shows its own target", () => expect(whyLine([base], { state: "auto" }, up)).toBe("Apple in control · 1 200 rpm"));
  it("apple with the fan off", () =>
    expect(whyLine([{ ...base, apple_target: 0 }], { state: "auto" }, up)).toBe("Apple in control · fan off"));
  it("monitor only shows the reason", () =>
    expect(whyLine([], { state: "monitor_only", reason: "No fan on this Mac" }, up)).toBe("No fan on this Mac"));
  it("service down", () => expect(whyLine([base], { state: "auto" }, { up: false })).toBe("siliconfand isn't running"));
});

describe("winner", () => {
  it("highest active above apple", () => {
    expect(winner({ rpm: 3000, apple: 1200, per_curve: [["a", { state: "active", rpm: 2000 }], ["b", { state: "active", rpm: 3000 }]] })).toBe("b");
    expect(winner({ rpm: 1200, apple: 1200, per_curve: [["a", { state: "active", rpm: 1000 }]] })).toBeNull();
  });
});

describe("pillState", () => {
  it("status_pill_shows_service_down", () => {
    expect(pillState({ up: false, reason: "x" }, { state: "auto" })).toEqual({ kind: "down", text: "Service not running" });
    expect(pillState(up, { state: "controlling" })).toEqual({ kind: "siliconfan", text: "SiliconFan in control" });
    expect(pillState(up, { state: "auto" })).toEqual({ kind: "apple", text: "Apple in control" });
    expect(pillState(up, { state: "monitor_only", reason: "r" })).toEqual({ kind: "monitor", text: "Monitor only — r" });
  });
});
