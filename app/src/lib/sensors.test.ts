import { describe, expect, it } from "vitest";
import { isRawSmc, shownSensors } from "./sensors";
import type { MetricInfo } from "./ipc";

const m = (id: string, label: string): MetricInfo => ({ id, label, group: "temperature", unit: "celsius" });

describe("raw SMC sensors are hidden", () => {
  it("a smc key still under its code is raw", () => {
    expect(isRawSmc(m("smc.TCMz", "TCMz"))).toBe(true);
    expect(isRawSmc(m("smc.Tp00", "CPU die sensor 1"))).toBe(false);
    expect(isRawSmc(m("hwmon.nvme.composite", "Composite"))).toBe(false);
  });

  it("shows named and non-SMC sensors, plus any kept id", () => {
    const all = [m("smc.TCMz", "TCMz"), m("smc.Tp00", "CPU die sensor 1"), m("hwmon.x", "X"), m("smc.Tg0f", "Tg0f")];
    expect(shownSensors(all).map((i) => i.id)).toEqual(["smc.Tp00", "hwmon.x"]);
    expect(shownSensors(all, ["smc.Tg0f"]).map((i) => i.id)).toEqual(["smc.Tp00", "hwmon.x", "smc.Tg0f"]);
  });
});
