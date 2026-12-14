// Finds which unnamed SMC keys follow the Identify load phases.
export interface Phase { kind: "idle" | "cpu" | "gpu" | "mem"; from: number; to: number }
export type LoadKind = "cpu" | "gpu" | "mem";
export interface Candidate { key: string; kind: LoadKind; family: "power" | "temp"; r: number; suggested: string }

/** A key must track its phase at least this well… */
export const MIN_R = 0.6;
/** …and beat its next-best phase by this much, or it's ambiguous. */
export const MIN_MARGIN = 0.2;

function pearson(x: number[], y: number[]): number {
  const n = x.length;
  if (n < 3) return 0;
  const mx = x.reduce((a, b) => a + b, 0) / n, my = y.reduce((a, b) => a + b, 0) / n;
  let sxy = 0, sxx = 0, syy = 0;
  for (let i = 0; i < n; i++) {
    const dx = x[i] - mx, dy = y[i] - my;
    sxy += dx * dy; sxx += dx * dx; syy += dy * dy;
  }
  return sxx > 0 && syy > 0 ? sxy / Math.sqrt(sxx * syy) : 0;
}

const NAMES: Record<LoadKind, { power: string; temp: string }> = {
  cpu: { power: "CPU Power", temp: "CPU die" },
  gpu: { power: "GPU Power", temp: "GPU die" },
  mem: { power: "DRAM Power", temp: "DRAM" },
};

/**
 * For each key and load kind: Pearson r between the key and a 0/1 indicator over samples in
 * idle (0) and that kind's phases (1); other load phases are left out. A key is a candidate
 * for its best kind when r ≥ MIN_R and r beats every other kind by ≥ MIN_MARGIN.
 */
export function candidates(series: Record<string, { t: number[]; v: number[] }>, phases: Phase[]): Candidate[] {
  const phaseAt = (t: number) => phases.find((p) => t >= p.from && t < p.to)?.kind;
  const out: Candidate[] = [];
  for (const [key, s] of Object.entries(series)) {
    const family = key[0] === "P" ? "power" : key[0] === "T" ? "temp" : null;
    if (!family) continue;
    const scores = (["cpu", "gpu", "mem"] as LoadKind[]).map((kind) => {
      const x: number[] = [], y: number[] = [];
      s.t.forEach((t, i) => {
        const p = phaseAt(t);
        if (p === "idle" || p === kind) { x.push(s.v[i]); y.push(p === kind ? 1 : 0); }
      });
      return { kind, r: pearson(x, y) };
    }).sort((a, b) => b.r - a.r);
    const [best, next] = scores;
    if (best.r >= MIN_R && best.r - next.r >= MIN_MARGIN) {
      const base = NAMES[best.kind][family];
      out.push({ key, kind: best.kind, family, r: best.r, suggested: family === "temp" ? `${base} (${key})` : base });
    }
  }
  return out.sort((a, b) => b.r - a.r);
}
