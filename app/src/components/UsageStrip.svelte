<script lang="ts">
  import { stripBars } from "../lib/accel";
  import { store } from "../lib/store.svelte";

  /**
   * Last 30 s of a metric as bars, in the CPU core-bar style: a percent by default, or any
   * reading with `full` the value at the top (`scale` names it for the tooltip).
   */
  let { id, color, full = 100, scale }: { id?: string; color: string; full?: number; scale?: string } = $props();
  const bars = $derived((void store.tick, stripBars(id ? store.series(id, store.now - 30).v.map((x) => (x / full) * 100) : [])));
</script>

<div class="bars" title={scale ? `last 30 s · top = ${scale}` : "last 30 s"}>
  {#each bars as b, i (i)}
    <i style="height:{Math.max(6, b)}%;background:var({color})"></i>
  {/each}
</div>

<style>
  .bars { display: grid; grid-template-columns: repeat(30, 1fr); gap: 2px; height: 34px; align-items: end; margin-top: 5px; }
  .bars i { border-radius: 2px 2px 1px 1px; }
</style>
