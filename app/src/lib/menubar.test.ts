import { beforeEach, describe, expect, it } from "vitest";
import { addItem, BUILTIN, matches, menubarItems, moveItem, removeItem, saveMenubarItems } from "./menubar";
import type { MetricInfo } from "./ipc";

beforeEach(() => localStorage.clear());

const m = (id: string, label: string): MetricInfo => ({ id, label, group: "temperature", unit: "celsius" });

describe("menu bar items", () => {
  it("defaults_to_temp_fan_power", () => {
    expect(menubarItems()).toEqual(["@temp", "@fan", "@power"]);
    expect(BUILTIN["@temp"]).toBe("CPU temperature");
  });

  it("saves_and_reads_back", () => {
    saveMenubarItems(["@fan", "gpu.die.max"]);
    expect(menubarItems()).toEqual(["@fan", "gpu.die.max"]);
  });

  it("junk_falls_back_to_defaults", () => {
    localStorage.setItem("sf.menubar", "{nope");
    expect(menubarItems()).toEqual(["@temp", "@fan", "@power"]);
    localStorage.setItem("sf.menubar", "[]");
    expect(menubarItems()).toEqual(["@temp", "@fan", "@power"]);
  });

  it("add_remove_move", () => {
    let v = addItem(["@temp"], "gpu.die.max");
    expect(addItem(v, "gpu.die.max")).toEqual(v); // no duplicates
    v = addItem(v, "@power");
    expect(v).toEqual(["@temp", "gpu.die.max", "@power"]);
    expect(moveItem(v, 2, -1)).toEqual(["@temp", "@power", "gpu.die.max"]);
    expect(moveItem(v, 0, -1)).toEqual(v); // already first
    expect(removeItem(v, 1)).toEqual(["@temp", "@power"]);
  });

  it("search_matches_label_or_id_case_insensitive_and_skips_chosen", () => {
    const all = [m("gpu.die.max", "GPU die (hottest)"), m("smc.TB0T", "Battery"), m("cpu.die.max", "CPU die")];
    expect(matches(all, "gpu", []).map((x) => x.id)).toEqual(["gpu.die.max"]);
    expect(matches(all, "tb0t", []).map((x) => x.id)).toEqual(["smc.TB0T"]);
    expect(matches(all, "die", ["cpu.die.max"]).map((x) => x.id)).toEqual(["gpu.die.max"]);
    expect(matches(all, "", [])).toEqual([]);
  });
});
