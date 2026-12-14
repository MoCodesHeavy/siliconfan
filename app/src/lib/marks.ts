export interface FanEvent { t: number; kind: "take" | "give" }

/** Where `fan.controlling` changes: 0→1 SiliconFan took over, 1→0 handed back to Apple. */
export function fanEvents(t: number[], v: number[]): FanEvent[] {
  const out: FanEvent[] = [];
  for (let i = 1; i < v.length; i++) {
    if (v[i - 1] < 0.5 && v[i] >= 0.5) out.push({ t: t[i], kind: "take" });
    else if (v[i - 1] >= 0.5 && v[i] < 0.5) out.push({ t: t[i], kind: "give" });
  }
  return out;
}
