<script lang="ts">
  import LiveChart from "../lib/charts/LiveChart.svelte";
  import type { SeriesSpec } from "../lib/charts/sync.svelte";
  import type { FanEvent } from "../lib/marks";
  import type { Unit } from "../lib/ipc";
  import { store } from "../lib/store.svelte";
  import { ui } from "../lib/ui.svelte";
  import { fmtValue, unitLabel } from "../lib/format";

  export interface Want { role: string; label: string; color: string; fill?: boolean; missing?: string }
  let { title, wants, unit, marks, height = 120, extra = [] }: {
    title: string; wants: Want[]; unit: Unit; marks: FanEvent[]; height?: number; extra?: SeriesSpec[];
  } = $props();

  let hidden = $state(new Set<string>());
  /** Wanted roles that exist here (repeats expanded), plus pinned extras. */
  const present = $derived.by(() => {
    void store.info;
    const out: (SeriesSpec & { role: string })[] = [];
    for (const w of wants) {
      for (const m of store.byRole(w.role)) out.push({ id: m.id, role: w.role, label: w.label, color: w.color, unit, fill: w.fill });
    }
    return [...out, ...extra.map((e) => ({ ...e, role: e.id }))];
  });
  const missing = $derived(wants.filter((w) => !store.byRole(w.role).length && w.missing));
  const shown = $derived(present.filter((s) => !hidden.has(s.id)));
  const head = $derived((void store.tick, present[0] ? store.latest(present[0].id) : undefined));

  function toggle(id: string) {
    const n = new Set(hidden);
    if (n.has(id)) n.delete(id); else n.add(id);
    hidden = n;
  }
  /** Bytes/s axis ticks in GB/s ("10G"). */
  const gbps = (v: number) => `${+(v / 1e9).toFixed(1)}G`;
</script>

<section class="panel glass">
  <div class="ch">
    <span class="t">{title}</span>
    <span class="leg">
      {#each present as s (s.id)}
        <button class:off={hidden.has(s.id)} style="color:var({s.color})" onclick={() => toggle(s.id)}>● {s.label}</button>
      {/each}
      {#each missing as w (w.role)}
        <span class="miss" title={w.missing}>● {w.label}</span>
      {/each}
    </span>
    <span class="now num">{fmtValue(head, unit)}<small>{unitLabel(head, unit)}</small></span>
  </div>
  {#if shown.length}
    <LiveChart name={title} series={shown} windowS={ui.windowS} {height} {marks} axisValue={unit === "bytes_per_second" ? gbps : undefined} />
  {:else}
    <div class="empty dim" style="height:{height}px">{store.service.up ? "No readings for this chart on this Mac" : "siliconfand isn't running"}</div>
  {/if}
</section>

<style>
  .panel { border-radius: 20px; padding: 10px 14px 6px; min-width: 0; }
  .ch { display: flex; align-items: baseline; gap: 12px; margin-bottom: 2px; min-width: 0; }
  .t { font-weight: 600; white-space: nowrap; }
  .leg { display: flex; gap: 10px; flex-wrap: wrap; font-size: 12px; min-width: 0; }
  .leg button { background: none; border: 0; padding: 0; cursor: pointer; white-space: nowrap; }
  .leg button.off { opacity: 0.35; }
  .miss { opacity: 0.35; color: var(--dim); white-space: nowrap; }
  .now { margin-left: auto; font-size: 20px; font-weight: 650; letter-spacing: -0.02em; white-space: nowrap; }
  .now small { font-size: 12px; color: var(--dim); font-weight: 500; margin-left: 3px; }
  .empty { display: grid; place-items: center; }
</style>
