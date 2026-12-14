import type { FanStatus, MetricInfo, MetricsMsg, Service, Status, SystemInfo } from "./ipc";
import { Ring } from "./ring";

export const CAPACITY = 3600;

/** Live state for the whole UI. Buffers are plain (not reactive); `tick` bumps once per message. */
export class Store {
  info = $state(new Map<string, MetricInfo>());
  system = $state<SystemInfo | null>(null);
  status = $state<Status>({ state: "auto" });
  fans = $state<FanStatus[]>([]);
  service = $state<Service>({ up: false, reason: "connecting…" });
  paused = $state(false);
  tick = $state(0);
  now = $state(0);
  private rings = new Map<string, Ring>();

  private ring(id: string): Ring {
    let r = this.rings.get(id);
    if (!r) this.rings.set(id, (r = new Ring(CAPACITY)));
    return r;
  }

  ingest(m: MetricsMsg) {
    // Sent only when new to this window (null otherwise), e.g. after a sensor was renamed.
    if (m.info) this.info = new Map(m.info.map((i) => [i.id, i]));
    for (const s of m.samples) this.ring(s.id).push(m.t, s.value);
    this.status = m.status;
    this.fans = m.fans ?? [];
    this.now = m.t;
    this.tick++;
  }

  /** Daemon history (at startup, or what a hidden window missed) merged with what was received
   *  live, in time order; at the same timestamp the live value wins. */
  loadHistory(h: Record<string, [number, number][]>) {
    for (const [id, pts] of Object.entries(h)) {
      const live = this.rings.get(id)?.since(0) ?? { t: [], v: [] };
      const byT = new Map<number, number>(pts);
      live.t.forEach((t, i) => byT.set(t, live.v[i]));
      const r = new Ring(CAPACITY);
      for (const t of [...byT.keys()].sort((x, y) => x - y)) r.push(t, byT.get(t)!);
      this.rings.set(id, r);
    }
    this.tick++;
  }

  byRole(role: string): MetricInfo[] {
    return [...this.info.values()].filter((i) => i.role === role).sort((a, b) => a.id.localeCompare(b.id));
  }

  series(id: string, since: number): { t: number[]; v: number[] } {
    return this.rings.get(id)?.since(since) ?? { t: [], v: [] };
  }

  at(id: string, t: number): number | undefined {
    return this.rings.get(id)?.at(t);
  }

  latest(id: string): number | undefined {
    return this.rings.get(id)?.last()?.[1];
  }
}

export const store = new Store();
