import { fmtNum } from "./format";

export interface AneHeadline { value?: string; tag?: string }

/** Above this the Neural Engine is working (j493: ~9 GB/s busy, ≤ 0.05 GB/s otherwise). */
export const ANE_ACTIVE_BYTES_PER_S = 0.2e9;

/** The top of the macOS activity strip: Vision flat out moves 9–11 GB/s on a j493. */
export const ANE_STRIP_FULL_BYTES_PER_S = 20e9;

/**
 * Sidebar Neural Engine readout. Fedora: load % from the experimental driver. macOS: active or
 * idle from its memory traffic (macOS has no ANE load or power without powermetrics). Else why not.
 */
export function aneHeadline(load: number | undefined, traffic?: number): AneHeadline {
  if (load !== undefined) return { value: fmtNum(load, "percent") };
  if (traffic !== undefined) return { value: traffic >= ANE_ACTIVE_BYTES_PER_S ? "active" : "idle" };
  return { tag: "driver not loaded" };
}

/** Where the Neural Engine's watts are: its own reading, else in a shared CPU figure, else none. */
export function anePower(own: number | undefined, cpuPowerLabel: string | undefined): string {
  if (own !== undefined) return fmtNum(own, "watt");
  if (cpuPowerLabel?.includes("Neural Engine")) return "power in CPU + ANE";
  return "";
}
