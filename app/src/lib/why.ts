import { fmtRpm } from "./format";
import type { FanStatus, Service, Status, TargetDecision } from "./ipc";

/** Mirrors Rust `TargetDecision::winner`: the active curve asking most, if above Apple. */
export function winner(d: TargetDecision): string | null {
  let best: [string, number] | null = null;
  for (const [name, s] of d.per_curve) {
    if (s.state === "active" && s.rpm > d.apple && (!best || s.rpm > best[1])) best = [name, s.rpm];
  }
  return best?.[0] ?? null;
}

/** One line saying who drives the fan and why (fan 1 when there are two). */
export function whyLine(fans: FanStatus[], status: Status, service: Service): string {
  if (!service.up) return "siliconfand isn't running";
  if (status.state === "monitor_only") return status.reason;
  const f = fans[0];
  if (!f) return "Apple in control";
  if (f.mode.mode === "manual") {
    const lost = f.decision.per_curve.find(([, s]) => s.state === "lost");
    if (lost) return `SiliconFan · ${lost[0]} sensor stopped reading → full fan`;
    if (f.ramp_hold_s !== null && f.decision.rpm < f.mode.rpm) {
      return `SiliconFan · holding ${fmtRpm(f.mode.rpm)} rpm, lowering in ${f.ramp_hold_s} s`;
    }
    const w = winner(f.decision);
    return w ? `SiliconFan · ${w} curve → ${fmtRpm(f.decision.rpm)} rpm` : `SiliconFan · ${fmtRpm(f.mode.rpm)} rpm`;
  }
  const t = f.apple_target ?? 0;
  return t < 50 ? "Apple in control · fan off" : `Apple in control · ${fmtRpm(t)} rpm`;
}

export type PillKind = "apple" | "siliconfan" | "monitor" | "down";
export function pillState(service: Service, status: Status): { kind: PillKind; text: string } {
  if (!service.up) return { kind: "down", text: "Service not running" };
  if (status.state === "controlling") return { kind: "siliconfan", text: "SiliconFan in control" };
  if (status.state === "monitor_only") return { kind: "monitor", text: `Monitor only — ${status.reason}` };
  return { kind: "apple", text: "Apple in control" };
}
