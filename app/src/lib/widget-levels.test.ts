import { describe, expect, it } from "vitest";
// @ts-expect-error plain JS module shared with the Plasma widget's QML
import { fraction, items, launchCommand, tempColor } from "../../../widget-kde/package/contents/ui/levels.mjs";

describe("taskbar widget levels", () => {
  it("fraction clamps to 0–1 and treats missing as 0", () => {
    expect(fraction(9000, 7199)).toBe(1);
    expect(fraction(undefined, 7199)).toBe(0);
    expect(fraction(3600, 7200)).toBe(0.5);
    expect(fraction(-5, 100)).toBe(0);
  });
  it("tempColor uses flat colours by level", () => {
    expect(tempColor(59)).toBe("#6fe08a"); // the Mac menu bar's green / orange / red
    expect(tempColor(60)).toBe("#ff9f43");
    expect(tempColor(80)).toBe("#ff5a5a");
  });
  it("launches the app detached, so later clicks still work", () => {
    expect(launchCommand()).toMatch(/^setsid -f siliconfan\b/);
  });
  it("items read like the Mac menu bar: a bar before each value", () => {
    const snap = { cpu_die: 47.4, temp_max: 60, fan_rpm: 3980, fan_max: 7960, power_system: 6.43 };
    expect(items(snap, true)).toEqual([
      { text: "47°", f: 0.474, c: "#6fe08a" },
      { text: "3 980 rpm", f: 0.5, c: "#40e0c4" },
      { text: "6.4 W", f: 6.43 / 30, c: "#ffd060" },
    ]);
  });
  it("items show – and empty bars with no reading or no service", () => {
    expect(items({ temp_max: 81 }, true).map((i: { text: string }) => i.text)).toEqual(["81°", "–", "–"]);
    expect(items({ cpu_die: 50, fan_rpm: 2000, fan_max: 7000, power_system: 5 }, false).map((i: { text: string; f: number }) => [i.text, i.f])).toEqual([["–", 0], ["–", 0], ["–", 0]]);
  });
  it("items take D-Bus values that are wrapped, not plain numbers", () => {
    const boxed = (v: number) => ({ valueOf: () => v }); // how plasmashell hands over a double
    expect(items({ cpu_die: boxed(47.4), fan_rpm: boxed(3980), fan_max: boxed(7960), power_system: boxed(6.43) }, true).map((i: { text: string }) => i.text))
      .toEqual(["47°", "3 980 rpm", "6.4 W"]);
  });
});
