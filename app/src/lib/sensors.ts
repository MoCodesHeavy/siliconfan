import type { MetricInfo, SystemInfo } from "./ipc";

/** Why an SMC-backed reading (die temps, CPU/GPU/ANE/DRAM power) isn't shown. */
export function smcReason(system: SystemInfo | null): string {
  const s = system?.smc;
  if (!s || s.state === "not_loaded") return "extra sensors module not loaded";
  if (s.state === "error") return `extra sensors error: ${s.message}`;
  return "run Identify sensors";
}

/** An SMC key nobody has named yet (still labelled with its 4-character code). */
export function isRawSmc(i: MetricInfo): boolean {
  return i.id.startsWith("smc.") && i.label === i.id.slice(4);
}

/** Sensors to list: everything except raw SMC keys, but always the ids in `keep`. */
export function shownSensors(all: Iterable<MetricInfo>, keep: string[] = []): MetricInfo[] {
  return [...all].filter((i) => !isRawSmc(i) || keep.includes(i.id));
}
