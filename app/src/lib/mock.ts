// Browser-only stand-in for the daemon, shaped like the M2 MacBook Pro (j493). Never used in Tauri.
import type { Config, FanStatus, MetricInfo, MetricsMsg, Service, Source, SystemInfo } from "./ipc";

const H = "hwmon.macsmc_hwmon.";
const info: MetricInfo[] = [
  { id: H + "total-system-power", label: "Total System Power", group: "power", unit: "watt", role: "power.system" },
  { id: H + "heatpipe-power", label: "Heatpipe Power", group: "power", unit: "watt", role: "power.heatpipe" },
  { id: H + "ac-input-power", label: "AC Input Power", group: "power", unit: "watt", role: "power.ac_in" },
  { id: H + "ac-input-current", label: "AC Input Current", group: "current", unit: "ampere", role: "current.ac_in" },
  { id: H + "nand-flash-temperature", label: "NAND Flash Temperature", group: "temperature", unit: "celsius" },
  { id: H + "charge-regulator-temp", label: "Charge Regulator Temp", group: "temperature", unit: "celsius" },
  { id: "temp.max", label: "Hottest sensor", group: "temperature", unit: "celsius", role: "temp.max" },
  { id: "cpu.freq.policy0", label: "Blizzard ×4 clock", group: "clock", unit: "mhz", role: "clock.cluster.e" },
  { id: "cpu.freq.policy4", label: "Avalanche ×4 clock", group: "clock", unit: "mhz", role: "clock.cluster.p" },
  ...[0, 1, 2, 3, 4, 5, 6, 7].map((c): MetricInfo => ({ id: `cpu.load.core${c}`, label: `CPU ${c} load`, group: "load", unit: "percent", role: `load.core.${c}` })),
  { id: "mem.used", label: "Memory used", group: "memory", unit: "bytes", role: "mem.used" },
  { id: "mem.total", label: "Memory total", group: "memory", unit: "bytes", role: "mem.total" },
  { id: H + "fan", label: "Fan", group: "fan", unit: "rpm", role: "fan.actual" },
  { id: H + "fan-target", label: "Fan target", group: "fan", unit: "rpm", role: "fan.target" },
  { id: "fan.controlling", label: "SiliconFan in control", group: "fan", unit: "percent", role: "fan.controlling" },
  { id: "smc.Tp01", label: "CPU die sensor 2", group: "temperature", unit: "celsius" },
  { id: "smc.PZ1C", label: "PZ1C", group: "power", unit: "watt" },
  { id: "ane.load", label: "Neural Engine load", group: "load", unit: "percent", role: "ane.load" },
  { id: "ane.jobs", label: "Neural Engine jobs", group: "load", unit: "count", role: "ane.jobs" },
  { id: "gpu.load", label: "GPU usage", group: "load", unit: "percent", role: "load.gpu" },
  { id: "gpu.die.max", label: "GPU die (hottest)", group: "temperature", unit: "celsius", role: "gpu.die.max" },
  { id: "smc.PP1b", label: "GPU power", group: "power", unit: "watt", role: "power.gpu" },
];

const system: SystemInfo = {
  soc: "t8112", board: "j493",
  chip: { name: "Apple M2", codename: "Staten", process: "TSMC N5P", transistors_b: 20 },
  board_facts: { model: "MacBook Pro (13-inch, M2, 2022)" },
  clusters: [
    { name: "Blizzard", core_type: "efficiency", cpus: [0, 1, 2, 3], max_mhz: 2424 },
    { name: "Avalanche", core_type: "performance", cpus: [4, 5, 6, 7], max_mhz: 3204 },
  ],
  gpu: { generation: "G14G", cores: 10, max_mhz: 1398 },
  ane: { cores: 16, tops: 15.8 },
  memory: { total_bytes: 7.6e9, kind: "LPDDR5-6400", bus_bits: 128, peak_gbs: 100 },
  smc: { state: "active", keys: 2 },
};

let config: Config = {
  mode: "custom", poll_ms: 1000, down_delay_s: 10, history_len: 3600,
  rewrite_threshold_rpm: 50,
  curves: [
    { name: "cpu", input: "cpu.die.max", points: [[50, 1200], [60, 2500], [70, 4000], [80, 5500], [88, 7199]], enabled: true },
    { name: "heatpipe", input: H + "heatpipe-power", points: [[8, 1200], [15, 3000], [20, 4500], [25, 6000]], enabled: true },
    { name: "cpu-load", input: "cpu.load.total", points: [[50, 1200], [100, 3000]], enabled: true },
  ],
};

/** Deterministic pseudo-random in [0, 1). */
function rng(seed: number) {
  return () => ((seed = (seed * 1664525 + 1013904223) >>> 0) / 2 ** 32);
}

export function makeMock(start = Math.floor(Date.now() / 1000)) {
  const rand = rng(42);
  let t = start - 3600, temp = 40, fan = 0, ctrl = false, over = 0, under = 0;
  function step(): MetricsMsg {
    t++;
    const load = Math.min(1, (Math.sin(t / 23) + Math.sin(t / 9.1) * 0.5 + 1.5) / 3 + (t % 140 > 80 && t % 140 < 115 ? 0.55 : 0));
    const hp = 1 + load * load * 16 + rand();
    temp += (36 + load * 18 - temp) * 0.08;
    const want = hp < 8 ? 0 : Math.min(6000, 1200 + (hp - 8) * 257);
    over = want > 1400 ? over + 1 : 0;
    if (!ctrl && over >= 3) ctrl = true;
    else if (ctrl && want <= 1200 && ++under >= 10) { ctrl = false; under = 0; }
    else if (want > 1200) under = 0;
    const target = ctrl ? want : load > 0.3 ? 1200 : 0;
    fan += (target - fan) * 0.35;
    const p = Math.min(3204, 600 + load * 2700 + rand() * 150), e = Math.min(2424, 900 + load * 1400 + rand() * 100);
    const v: Record<string, number> = {
      [H + "total-system-power"]: hp + 7 + rand(), [H + "heatpipe-power"]: hp, [H + "ac-input-power"]: 50,
      [H + "ac-input-current"]: 2.55, [H + "nand-flash-temperature"]: temp, [H + "charge-regulator-temp"]: temp + 5,
      "temp.max": temp + 5, "cpu.freq.policy0": e, "cpu.freq.policy4": p,
      "mem.used": 5.4e9 + rand() * 1e8, "mem.total": 7.6e9,
      [H + "fan"]: fan, [H + "fan-target"]: target, "fan.controlling": ctrl ? 1 : 0,
      "smc.Tp01": temp + 12, "smc.PZ1C": hp * 0.6,
      "ane.load": t % 90 < 30 ? 55 + rand() * 30 : rand() * 3, "ane.jobs": Math.floor(t / 2),
      "gpu.load": t % 60 < 20 ? 40 + rand() * 50 : rand() * 4, "gpu.die.max": temp + 3, "smc.PP1b": t % 60 < 20 ? 1.5 + rand() : 0.05,
    };
    for (let c = 0; c < 8; c++) v[`cpu.load.core${c}`] = Math.min(100, load * 100 * (c < 4 ? 0.75 : 1) * (0.6 + rand() * 0.6));
    const fanStatus: FanStatus = {
      index: 0,
      mode: ctrl ? { mode: "manual", rpm: target, apple_at_takeover: 1200 } : { mode: "apple" },
      decision: { rpm: Math.max(want, 1200), apple: 1200, per_curve: [["cpu", { state: "inactive" }], ["heatpipe", { state: "active", rpm: Math.max(1200, want) }], ["cpu-load", { state: "active", rpm: 1200 + load * 1800 }]] },
      apple_target: 1200, min: 1199, max: 7199, ramp_hold_s: null,
    };
    return {
      type: "metrics", t, info, samples: Object.entries(v).map(([id, value]) => ({ id, value })),
      status: ctrl ? { state: "controlling" } : { state: "auto" }, fans: [fanStatus],
    };
  }
  const history: Record<string, [number, number][]> = {};
  for (let i = 0; i < 3599; i++) for (const s of step().samples) (history[s.id] ??= []).push([t, s.value]);
  return { step, history };
}

export function mockSource(): Source {
  const m = makeMock();
  const metricsCbs: ((x: MetricsMsg) => void)[] = [];
  setInterval(() => { const x = m.step(); metricsCbs.forEach((cb) => cb(x)); }, 1000);
  let recording = false;
  return {
    onMetrics: (cb) => metricsCbs.push(cb),
    onService: (cb: (s: Service) => void) => setTimeout(() => cb({ up: true }), 0),
    onConfig: () => {},
    quitApp: async () => {},
    openMini: async () => {},
    openMain: async () => {},
    hideMain: async () => {},
    setMinimizeTo: async () => {},
    setGlassStyle: async () => {},
    setMenubarItems: async () => {},
    onToast: () => {},
    getHistory: async (ids) => Object.fromEntries(ids.map((id) => [id, m.history[id] ?? []])),
    getConfig: async () => structuredClone(config),
    setConfig: async (c) => { config = JSON.parse(JSON.stringify(c)); }, // c may hold Svelte state proxies
    getSystemInfo: async () => system,
    getInfo: async () => info,
    canWrite: async () => true,
    startRecording: async () => { recording = true; return "~/Documents/SiliconFan/siliconfan-mock.csv"; },
    stopRecording: async () => { recording = false; return "~/Documents/SiliconFan/siliconfan-mock.csv"; },
    rendererCpu: async () => (recording ? 1.2 : 0.8),
    glassBackend: async () => "none", // a browser tab can't be see-through
  };
}
