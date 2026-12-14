<script lang="ts">
  import { sparkPoints } from "../lib/spark";
  import Sheet from "./Sheet.svelte";
  import { store } from "../lib/store.svelte";
  import { ui } from "../lib/ui.svelte";
  import { fmtNum } from "../lib/format";
  import type { Group } from "../lib/ipc";
  import { shownSensors, smcReason } from "../lib/sensors";

  const order: Group[] = ["temperature", "power", "current", "voltage", "clock", "load", "memory", "fan"];
  // Raw SMC codes are hidden: only sensors with a real name are listed (pinned ones stay).
  const shown = $derived(shownSensors(store.info.values(), ui.pins));
  const groups = $derived(order
    .map((g) => ({ g, items: shown.filter((i) => i.group === g).sort((a, b) => a.label.localeCompare(b.label, undefined, { numeric: true })) }))
    .filter((x) => x.items.length));
  const pinnable = (unit: string) => unit === "watt" || unit === "mhz" || unit === "celsius";

  function spark(id: string): string {
    void store.tick;
    return sparkPoints(store.series(id, store.now - 60).v, 80, 20);
  }
</script>

<Sheet title={`All sensors (${shown.length})`}>
  <div class="smc">
    <span class="dim">
      {#if store.system?.smc?.state === "active"}SMC module: {store.system.smc.keys} keys{:else}{smcReason(store.system)}{/if}
    </span>
    <button class="btn" disabled={store.system?.smc?.state !== "active"} onclick={() => (ui.sheet = "identify")}>Identify sensors…</button>
  </div>
  {#each groups as { g, items } (g)}
    <h3>{g[0].toUpperCase() + g.slice(1)}</h3>
    {#each items as i (i.id)}
      <div class="row">
        <span class="lbl" title={i.id}>{i.label}</span>
        <svg viewBox="0 0 80 20" class="spark"><polyline points={spark(i.id)} /></svg>
        <b class="num v">{(void store.tick, fmtNum(store.latest(i.id), i.unit))}</b>
        {#if pinnable(i.unit)}
          <button class="pin" class:on={ui.pins.includes(i.id)} title={ui.pins.includes(i.id) ? "Remove from chart" : "Add to chart"} onclick={() => ui.togglePin(i.id)}>📌</button>
        {:else}<span></span>{/if}
      </div>
    {/each}
  {/each}
</Sheet>

<style>
  .smc { display: flex; justify-content: space-between; align-items: center; gap: 10px; padding: 4px 6px 8px; }
  .btn { border: 0; border-radius: 99px; padding: 6px 14px; cursor: pointer; background: rgba(255, 255, 255, 0.12); }
  .btn:disabled { opacity: 0.45; cursor: not-allowed; }
  h3 { font-size: 12px; color: var(--dim); margin: 14px 0 4px; }
  .row { display: grid; grid-template-columns: 1fr 90px 110px 28px; gap: 10px; align-items: center; padding: 4px 6px; border-radius: 8px; }
  .row:hover { background: rgba(255, 255, 255, 0.06); }
  .lbl { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .v { text-align: right; }
  .spark { width: 80px; height: 20px; }
  .spark polyline { fill: none; stroke: var(--fan); stroke-width: 1.4; }
  .pin { background: none; border: 0; cursor: pointer; opacity: 0.3; filter: grayscale(1); }
  .pin.on { opacity: 1; filter: none; }
</style>
