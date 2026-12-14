import { beforeEach, expect, it } from "vitest";
import { render } from "@testing-library/svelte";
import Sidebar from "./Sidebar.svelte";
import { store } from "../lib/store.svelte";
import type { SystemInfo } from "../lib/ipc";

const sys = (smc: SystemInfo["smc"]): SystemInfo => ({
  soc: "t8112", board: "j493", chip: null, board_facts: null, clusters: [],
  gpu: null, ane: { cores: 16, tops: 15.8 }, memory: { total_bytes: null, kind: null, bus_bits: null, peak_gbs: null }, smc,
});

beforeEach(() => { store.info = new Map(); store.service = { up: true }; });

it("ane_row_has_no_smc_tag", () => {
  store.system = sys({ state: "active", keys: 400 });
  const a = render(Sidebar);
  expect(a.getByText("16-core · 15.8 TOPS")).toBeTruthy();
  expect(a.queryByText("run Identify sensors")).toBeNull();
  a.unmount();
});

it("gpu_row_shows_usage_line_and_strip", () => {
  store.system = { ...sys({ state: "active", keys: 400 }), gpu: { generation: "G14G", cores: 10, max_mhz: 1398 } };
  store.ingest({
    type: "metrics", t: 100, status: { state: "auto" }, fans: [],
    info: [
      { id: "gpu.load", label: "GPU usage", group: "load", unit: "percent", role: "load.gpu" },
      { id: "gpu.die.max", label: "GPU die (hottest)", group: "temperature", unit: "celsius", role: "gpu.die.max" },
      { id: "smc.PP1b", label: "GPU power", group: "power", unit: "watt", role: "power.gpu" },
    ],
    samples: [{ id: "gpu.load", value: 38 }, { id: "gpu.die.max", value: 47.2 }, { id: "smc.PP1b", value: 2.14 }],
  } as never);
  const a = render(Sidebar);
  expect(a.getByText("38 %")).toBeTruthy();
  expect(a.getByText("10-core · 47 °C · 2.1 W")).toBeTruthy();
  expect(a.container.querySelectorAll('[title="last 30 s"] i').length).toBe(60); // GPU and ANE strips
  a.unmount();
});

it("gpu_row_without_usage_says_why", () => {
  store.system = { ...sys({ state: "active", keys: 400 }), gpu: { generation: "G14G", cores: 10, max_mhz: 1398 } };
  const a = render(Sidebar);
  expect(a.getByText("usage needs the daemon")).toBeTruthy();
  a.unmount();
});

it("ane_block_says_driver_not_loaded_without_load", () => {
  store.system = sys({ state: "active", keys: 400 });
  const a = render(Sidebar);
  expect(a.getByText("driver not loaded")).toBeTruthy();
  a.unmount();
});

it("missing_reading_says_not_available_on_this_system", () => {
  store.system = sys({ state: "active", keys: 400 });
  const a = render(Sidebar);
  expect(a.getByText("not available on this system")).toBeTruthy();
  expect(a.queryByText("not on Linux yet")).toBeNull();
  a.unmount();
});

it("ane_on_macos_shows_activity_traffic_and_where_the_watts_are", () => {
  store.system = { ...sys({ state: "active", keys: 400 }), ane: { cores: 16, tops: 15.8 } };
  store.ingest({
    type: "metrics", t: 200, status: { state: "auto" }, fans: [],
    info: [
      { id: "ane.traffic", label: "Neural Engine memory traffic", group: "load", unit: "bytes_per_second", role: "ane.traffic" },
      { id: "cpu.power", label: "CPU + Neural Engine power", group: "power", unit: "watt", role: "power.cpu" },
    ],
    samples: [{ id: "ane.traffic", value: 9.3e9 }, { id: "cpu.power", value: 2.2 }],
  } as never);
  const a = render(Sidebar);
  expect(a.getByText("active")).toBeTruthy();
  expect(a.getByText("16-core · 15.8 TOPS · 9.3 GB/s · power in CPU + ANE")).toBeTruthy();
  expect(a.queryByText("driver not loaded")).toBeNull();
  // An activity strip over time, scaled to 20 GB/s: 9.3 GB/s → 46.5 % high.
  const strip = a.container.querySelector('[title="last 30 s · top = 20 GB/s memory traffic"]');
  expect(strip).toBeTruthy();
  expect((strip!.lastElementChild as HTMLElement).style.height).toBe("46.5%");
});

it("memory_bandwidth_shows_value_of_peak_and_a_strip", () => {
  store.system = { ...sys({ state: "active", keys: 400 }), memory: { total_bytes: 16e9, kind: "LPDDR5", bus_bits: 128, peak_gbs: 100 } };
  store.ingest({
    type: "metrics", t: 300, status: { state: "auto" }, fans: [],
    info: [{ id: "mem.bandwidth", label: "Memory bandwidth (DRAM)", group: "memory", unit: "bytes_per_second", role: "mem.bandwidth" }],
    samples: [{ id: "mem.bandwidth", value: 10.8e9 }],
  } as never);
  const a = render(Sidebar);
  expect(a.getByText("bandwidth 10.8 GB/s of 100 GB/s peak")).toBeTruthy();
  expect(a.queryByText("not available on this system")).toBeNull();
  const strip = a.container.querySelector('[title="last 30 s · top = 100 GB/s"]');
  expect((strip!.lastElementChild as HTMLElement).style.height).toBe("10.8%");
});
