import { describe, expect, it } from "vitest";
import { miniRows, startPosition } from "./mini";

const mon = [{ x: 0, y: 0, w: 2560, h: 1600 }];
const size = { w: 340, h: 150 };

describe("mini window", () => {
  it("saved_position_used_when_on_screen", () => {
    expect(startPosition({ x: 100, y: 200 }, mon, size)).toEqual({ x: 100, y: 200 });
  });
  it("offscreen_position_falls_back", () => {
    expect(startPosition({ x: 5000, y: 5000 }, mon, size)).toEqual({ x: 2560 - 340 - 24, y: 1600 - 150 - 24 });
    expect(startPosition(null, mon, size)).toEqual({ x: 2560 - 340 - 24, y: 1600 - 150 - 24 });
  });
  it("mini_rows_values", () => {
    const v: Record<string, number> = { "fan.actual": 5791.4, "cpu.die.max": 55.6, "power.system": 12.34 };
    const rows = miniRows((r) => v[r], true);
    expect(rows.map((r) => [r.label, r.role])).toEqual([["Fan", "fan.actual"], ["CPU die", "cpu.die.max"], ["System", "power.system"]]);
    expect(rows[0].value).toContain("5 791");
    expect(rows[0].value).toContain("rpm");
    expect(rows[1].value).toContain("56");
    expect(rows[1].value).toContain("°C");
    expect(rows[2].value).toContain("W");
  });
  it("mini_rows_hottest_fallback", () => {
    const rows = miniRows((r) => (r === "temp.max" ? 48.2 : undefined), true);
    expect(rows[1].label).toBe("Hottest");
    expect(rows[1].role).toBe("temp.max");
    expect(rows[1].value).toContain("48");
    expect(rows[0].value).toBe("–");
    expect(rows[2].value).toBe("–");
  });
  it("mini_shows_dash_when_service_down", () => {
    const rows = miniRows(() => 42, false);
    expect(rows.map((r) => r.value)).toEqual(["–", "–", "–"]);
  });
});
