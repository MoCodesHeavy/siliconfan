<script lang="ts">
  import { hover } from "../lib/charts/sync.svelte";
  import { store } from "../lib/store.svelte";
  import { fmtNum } from "../lib/format";

  const rows = $derived.by(() => {
    if (hover.t === null) return [];
    const t = hover.t;
    void store.tick;
    const seen = new Set<string>();
    return Object.values(hover.charts)
      .flat()
      .filter((s) => !seen.has(s.id) && !s.dashed && seen.add(s.id))
      .map((s) => ({ ...s, v: store.at(s.id, t) }))
      .filter((r) => r.v !== undefined);
  });
  const ago = $derived(hover.t === null ? 0 : store.now - hover.t);
  const left = $derived(Math.min(hover.x + 16, window.innerWidth - 230));
</script>

{#if hover.t !== null && rows.length}
  <div class="tip glass" style="left:{left}px;top:{hover.y + 14}px">
    <div class="dim when">{ago > 0 ? `${ago} s ago` : "now"}</div>
    {#each rows as r (r.id)}
      <div class="row"><span style="color:var({r.color})">{r.label}</span><b class="num">{fmtNum(r.v, r.unit)}</b></div>
    {/each}
  </div>
{/if}

<style>
  .tip { position: fixed; z-index: 50; pointer-events: none; padding: 8px 12px; border-radius: 14px; font-size: 12px; min-width: 190px; }
  .row { display: flex; justify-content: space-between; gap: 16px; }
  .when { margin-bottom: 2px; }
</style>
