import { describe, expect, it } from "vitest";
import { Store } from "./store.svelte";
import type { MetricsMsg } from "./ipc";

function msg(t: number, values: Record<string, number>, roles: Record<string, string> = {}): MetricsMsg {
  return {
    type: "metrics",
    t,
    info: Object.keys(values).map((id) => ({ id, label: id, group: "power", unit: "watt", role: roles[id] })),
    samples: Object.entries(values).map(([id, value]) => ({ id, value })),
    status: { state: "auto" },
    fans: [],
  };
}

describe("Store", () => {
  it("ring_buffer_caps_at_3600", () => {
    const s = new Store();
    for (let t = 1; t <= 3700; t++) s.ingest(msg(t, { a: t }));
    const ser = s.series("a", 0);
    expect(ser.t.length).toBe(3600);
    expect(ser.t[0]).toBe(101);
    expect(ser.v[3599]).toBe(3700);
  });

  it("byRole_orders_repeats_by_id", () => {
    const s = new Store();
    s.ingest(msg(1, { "fan.b": 1, "fan.a": 2, other: 3 }, { "fan.b": "fan.actual", "fan.a": "fan.actual" }));
    expect(s.byRole("fan.actual").map((i) => i.id)).toEqual(["fan.a", "fan.b"]);
    expect(s.byRole("nope")).toEqual([]);
  });

  it("series_respects_window", () => {
    const s = new Store();
    for (let t = 1; t <= 10; t++) s.ingest(msg(t, { a: t * 10 }));
    expect(s.series("a", 8)).toEqual({ t: [8, 9, 10], v: [80, 90, 100] });
    expect(s.latest("a")).toBe(100);
    expect(s.latest("missing")).toBeUndefined();
  });

  it("history_merges_before_live", () => {
    const s = new Store();
    s.ingest(msg(10, { a: 1 }));
    s.loadHistory({ a: [[7, 0.7], [8, 0.8], [10, 9]] });
    expect(s.series("a", 0)).toEqual({ t: [7, 8, 10], v: [0.7, 0.8, 1] });
  });

  it("history_fills_a_gap_between_live_points", () => {
    // A hidden window gets no live metrics; on show it fetches what it missed.
    const s = new Store();
    s.ingest(msg(10, { a: 1 }));
    s.ingest(msg(20, { a: 2 }));
    s.loadHistory({ a: [[10, 9], [11, 1.1], [12, 1.2], [20, 9]] });
    expect(s.series("a", 0)).toEqual({ t: [10, 11, 12, 20], v: [1, 1.1, 1.2, 2] });
  });

  it("at_finds_value_at_timestamp", () => {
    const s = new Store();
    for (let t = 1; t <= 5; t++) s.ingest(msg(t, { a: t * 2 }));
    expect(s.at("a", 3)).toBe(6);
    expect(s.at("a", 99)).toBeUndefined();
    expect(s.at("zz", 3)).toBeUndefined();
  });
});

describe("info sent once", () => {
  it("keeps_the_last_info_when_a_message_has_none", () => {
    const s = new Store();
    const info = [{ id: "a", label: "A", group: "power", unit: "watt" } as const];
    s.ingest({ type: "metrics", t: 1, info: [...info], samples: [{ id: "a", value: 1 }], status: { state: "auto" }, fans: [] } as never);
    s.ingest({ type: "metrics", t: 2, info: null, samples: [{ id: "a", value: 2 }], status: { state: "auto" }, fans: [] } as never);
    expect(s.info.get("a")?.label).toBe("A");
    expect(s.latest("a")).toBe(2);
    s.ingest({ type: "metrics", t: 3, info: [{ ...info[0], label: "Renamed" }], samples: [], status: { state: "auto" }, fans: [] } as never);
    expect(s.info.get("a")?.label).toBe("Renamed");
  });
});
