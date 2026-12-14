import { fmtRpm } from "./format";

type Pos = { x: number; y: number };
type Rect = { x: number; y: number; w: number; h: number };
const INSET = 24;

/** The saved spot if the whole window still fits on a monitor, else that monitor's bottom-right corner. */
export function startPosition(saved: Pos | null, monitors: Rect[], size: { w: number; h: number }): Pos {
  const fits = (m: Rect) => saved!.x >= m.x && saved!.y >= m.y && saved!.x + size.w <= m.x + m.w && saved!.y + size.h <= m.y + m.h;
  if (saved && monitors.some(fits)) return saved;
  const m = monitors[0] ?? { x: 0, y: 0, w: size.w + 2 * INSET, h: size.h + 2 * INSET };
  return { x: m.x + m.w - size.w - INSET, y: m.y + m.h - size.h - INSET };
}

const DASH = "–";

/** Fan, CPU die (or Hottest), System power. "–" for anything unknown, or everything while the service is down. */
export function miniRows(get: (role: string) => number | undefined, up: boolean): { label: string; value: string; role: string }[] {
  const val = (role: string, fmt: (v: number) => string) => {
    const v = up ? get(role) : undefined;
    return v === undefined || !Number.isFinite(v) ? DASH : fmt(v);
  };
  const die = get("cpu.die.max") !== undefined;
  const temp = die ? { label: "CPU die", role: "cpu.die.max" } : { label: "Hottest", role: "temp.max" };
  return [
    { label: "Fan", role: "fan.actual", value: val("fan.actual", (v) => `${fmtRpm(v)} rpm`) },
    { ...temp, value: val(temp.role, (v) => `${Math.round(v)} °C`) },
    { label: "System", role: "power.system", value: val("power.system", (v) => `${v.toFixed(1)} W`) },
  ];
}
