// Types mirror the daemon's JSON (crates/core/src/{metric,ipc,config,curve,control,sysinfo}.rs).
import { mockSource } from "./mock";

export type Group = "temperature" | "power" | "current" | "voltage" | "clock" | "load" | "memory" | "fan";
export type Unit = "celsius" | "watt" | "ampere" | "volt" | "mhz" | "percent" | "bytes" | "rpm" | "count" | "bytes_per_second";

export interface MetricInfo { id: string; label: string; group: Group; unit: Unit; role?: string }
export interface Sample { id: string; value: number }

export type Status = { state: "monitor_only"; reason: string } | { state: "auto" } | { state: "controlling" };
export type FanMode = { mode: "apple" } | { mode: "manual"; rpm: number; apple_at_takeover: number };
export type CurveState = { state: "active"; rpm: number } | { state: "inactive" } | { state: "lost" };
export interface TargetDecision { rpm: number; apple: number; per_curve: [string, CurveState][] }
export interface FanStatus {
  index: number; mode: FanMode; decision: TargetDecision; apple_target: number | null;
  min: number; max: number; ramp_hold_s: number | null;
}
export interface MetricsMsg {
  /** `info` is null when unchanged since this window last got it (the app sends it once). */
  type: "metrics"; t: number; info: MetricInfo[] | null; samples: Sample[]; status: Status; fans: FanStatus[];
}

export interface Curve { name: string; input: string; points: [number, number][]; enabled: boolean }
export interface Config {
  mode: "auto" | "custom"; poll_ms: number; down_delay_s: number; history_len: number; curves: Curve[];
  rewrite_threshold_rpm: number;
  sensor_names?: Record<string, { label: string }>;
}

export type CoreType = "efficiency" | "performance";
export interface ClusterInfo { name: string | null; core_type: CoreType; cpus: number[]; max_mhz: number; governor?: string | null }
export interface SystemInfo {
  soc: string | null; board: string | null;
  chip: { name: string; codename: string | null; process: string | null; transistors_b: number | null } | null;
  board_facts: { model: string } | null;
  clusters: ClusterInfo[];
  gpu: { generation: string | null; cores: number | null; max_mhz: number | null } | null;
  ane: { cores: number; tops: number } | null;
  memory: { total_bytes: number | null; kind: string | null; bus_bits: number | null; peak_gbs: number | null };
  smc?: SmcStatus;
}

export type SmcStatus = { state: "not_loaded" } | { state: "active"; keys: number } | { state: "error"; message: string };

export interface Service { up: boolean; reason?: string }

/** Everything the UI needs from the outside world. */
export interface Source {
  onMetrics(cb: (m: MetricsMsg) => void): void;
  onService(cb: (s: Service) => void): void;
  /** The config was changed outside this window (tray menu). */
  onConfig(cb: (c: Config) => void): void;
  /** A message from the app shell (tray errors). */
  onToast(cb: (t: { text: string; error?: boolean }) => void): void;
  getHistory(ids: string[], since: number): Promise<Record<string, [number, number][]>>;
  getConfig(): Promise<Config>;
  setConfig(c: Config): Promise<void>;
  getSystemInfo(): Promise<SystemInfo>;
  /** The metric list (sent once per window in metrics messages; this is for a window that missed it). */
  getInfo(): Promise<MetricInfo[]>;
  canWrite(): Promise<boolean>;
  startRecording(dir?: string): Promise<string>;
  stopRecording(): Promise<string>;
  rendererCpu(): Promise<number>;
  /** "kde-blur" (KWin) or "macos-glass" when the desktop is blurred behind the window, else "none". */
  glassBackend(): Promise<string>;
  /** Ends the app (tray included); the daemon keeps running. */
  quitApp(): Promise<void>;
  /** Shows the mini window and hides the main one. */
  openMini(): Promise<void>;
  /** Shows and focuses the main window and hides the mini one. */
  openMain(): Promise<void>;
  /** Hides the main window to the tray, freeing its memory until it is shown again. */
  hideMain(): Promise<void>;
  /** Tells the app shell the "Minimize to" setting (KDE Wayland minimize goes through it). */
  setMinimizeTo(setting: string): Promise<void>;
  /** Tells the app shell the Glass setting (macOS: Apple's clear or regular glass). */
  setGlassStyle(style: string): Promise<void>;
  /** macOS: the menu-bar items, in order (`@temp`, `@fan`, `@power` or sensor ids). */
  setMenubarItems(items: string[]): Promise<void>;
}

function tauriSource(): Source {
  // Loaded lazily so the browser (mock) build never touches Tauri internals.
  const core = import("@tauri-apps/api/core");
  const event = import("@tauri-apps/api/event");
  const call = async <T>(cmd: string, args?: Record<string, unknown>) => (await core).invoke<T>(cmd, args);
  return {
    // Only this window's own metrics: `listen` defaults to events sent to any window, so a
    // hidden window would parse every message meant for a shown one (~4 % CPU, 2026-12-05).
    onMetrics: (cb) =>
      void Promise.all([event, import("@tauri-apps/api/webviewWindow")]).then(([e, w]) =>
        e.listen<MetricsMsg>("metrics", (ev) => cb(ev.payload), { target: w.getCurrentWebviewWindow().label }),
      ),
    onService: (cb) => void event.then((e) => e.listen<Service>("service", (ev) => cb(ev.payload))),
    onConfig: (cb) => void event.then((e) => e.listen<Config>("config", (ev) => cb(ev.payload))),
    onToast: (cb) => void event.then((e) => e.listen<{ text: string; error?: boolean }>("toast", (ev) => cb(ev.payload))),
    getHistory: (ids, since) => call("get_history", { ids, since }),
    getConfig: () => call("get_config"),
    setConfig: (config) => call("set_config", { config }),
    getSystemInfo: () => call("get_system_info"),
    getInfo: () => call("get_info"),
    canWrite: () => call("can_write"),
    startRecording: (dir) => call("start_recording", { dir: dir ?? null }),
    stopRecording: () => call("stop_recording"),
    rendererCpu: () => call("renderer_cpu"),
    glassBackend: () => call("glass_backend"),
    quitApp: () => call("quit_app"),
    openMini: () => call("open_mini"),
    openMain: () => call("open_main"),
    hideMain: () => call("hide_main"),
    setMinimizeTo: (setting) => call("set_minimize_to", { setting }),
    setGlassStyle: (style) => call("set_glass_style", { style }),
    setMenubarItems: (items) => call("set_menubar_items", { items }),
  };
}

export const inTauri = () => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

let cached: Source | undefined;
export function source(): Source {
  return (cached ??= inTauri() ? tauriSource() : mockSource());
}
