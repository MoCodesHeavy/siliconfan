import { describe, expect, it, vi } from "vitest";
import { boot } from "./boot";
import type { MetricsMsg, Source } from "./ipc";
import { store } from "./store.svelte";

const msg = (t: number): MetricsMsg => ({
  type: "metrics", t, info: [{ id: "a", label: "a", group: "power", unit: "watt" }],
  samples: [{ id: "a", value: t }], status: { state: "auto" }, fans: [],
});

describe("boot", () => {
  it("fetches_what_a_hidden_window_missed", async () => {
    vi.useFakeTimers();
    let send: (m: MetricsMsg) => void = () => {};
    const getHistory = vi.fn(async (_ids: string[], since: number) => (since === 0 ? {} : { a: [[11, 11], [12, 12]] as [number, number][] }));
    const src = {
      onMetrics: (cb: (m: MetricsMsg) => void) => (send = cb), onService: () => {},
      getHistory, getSystemInfo: async () => ({}),
    } as unknown as Source;
    boot(src);
    vi.setSystemTime(1000_000); send(msg(10)); // first message: the 1 h history
    vi.setSystemTime(1001_000); send(msg(11)); // 1 s later: no gap
    expect(getHistory).toHaveBeenCalledTimes(1);
    vi.setSystemTime(1010_000); send(msg(20)); // 9 s of silence: the window was hidden
    expect(getHistory).toHaveBeenCalledTimes(2);
    expect(getHistory.mock.calls[1][1]).toBe(11);
    await vi.runAllTimersAsync();
    expect(store.series("a", 0).t.filter((t) => t >= 10)).toEqual([10, 11, 12, 20]);
    vi.useRealTimers();
  });

  it("asks_for_the_sensor_list_it_missed", async () => {
    let send: (m: MetricsMsg) => void = () => {};
    const info = [{ id: "b", label: "b", group: "power", unit: "watt" }] as const;
    const getInfo = vi.fn(async () => [...info]);
    const getHistory = vi.fn(async (_ids: string[], _since: number) => ({}));
    const src = {
      onMetrics: (cb: (m: MetricsMsg) => void) => (send = cb), onService: () => {},
      getHistory, getSystemInfo: async () => ({}), getInfo,
    } as unknown as Source;
    store.info = new Map();
    boot(src);
    // The window opened after the one message that carried the list.
    send({ ...msg(30), info: null, samples: [{ id: "b", value: 1 }] });
    send({ ...msg(31), info: null, samples: [{ id: "b", value: 2 }] });
    expect(getInfo).toHaveBeenCalledTimes(1); // one request, not one per message
    await vi.waitFor(() => expect(store.info.has("b")).toBe(true));
    await vi.waitFor(() => expect(getHistory.mock.calls.some((c) => c[0].includes("b"))).toBe(true));
  });
});
