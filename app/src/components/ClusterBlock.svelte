<script lang="ts">
  import type { ClusterInfo } from "../lib/ipc";
  import { store } from "../lib/store.svelte";
  import { fmtNum } from "../lib/format";
  import { loadCore, R } from "../lib/roles";

  let { cluster, index }: { cluster: ClusterInfo; index: number } = $props();
  const perf = $derived(cluster.core_type === "performance");
  const color = $derived(perf ? "--cpu" : "--ecpu");
  const title = $derived(`${cluster.name ?? (perf ? "Performance" : "Efficiency")} ×${cluster.cpus.length}`);
  /** Clock metric of this cluster: the nth one with this cluster's role. */
  const clockId = $derived.by(() => {
    const role = perf ? R.clockP : R.clockE;
    const same = store.system?.clusters.filter((c) => c.core_type === cluster.core_type) ?? [];
    return store.byRole(role)[same.indexOf(cluster)]?.id;
  });
  const clock = $derived((void store.tick, clockId ? store.latest(clockId) : undefined));
  const loads = $derived((void store.tick, cluster.cpus.map((c) => {
    const id = store.byRole(loadCore(c))[0]?.id;
    return id ? (store.latest(id) ?? 0) : 0;
  })));
</script>

<div class="blk" data-index={index}>
  <div class="h"><span><i class="sw" style="background:var({color})"></i>{title}</span><b class="num">{fmtNum(clock, "mhz")}</b></div>
  <div class="s mono">{perf ? "performance" : "efficiency"} cluster · max {fmtNum(cluster.max_mhz, "mhz")}</div>
  {#if cluster.governor}
    <div class="s mono" class:pinned={cluster.governor === "performance"} title={cluster.governor === "performance" ? "The 'performance' governor holds this cluster at its top clock even when idle (power profile throughput-performance)." : ""}>
      governor {cluster.governor}{cluster.governor === "performance" ? " · pinned at max" : ""}
    </div>
  {/if}
  <div class="bars" style="grid-template-columns:repeat({cluster.cpus.length},1fr)">
    {#each loads as l, i (i)}
      <i style="height:{Math.max(6, Math.min(100, l))}%;background:var({color})"></i>
    {/each}
  </div>
</div>

<style>
  .blk { padding: 7px 9px; border-radius: 12px; }
  .h { display: flex; justify-content: space-between; align-items: center; white-space: nowrap; }
  .s { font-size: 10.5px; color: var(--dim); white-space: nowrap; }
  .pinned { color: var(--pwr); }
  .bars { display: grid; gap: 3px; height: 34px; align-items: end; margin-top: 5px; }
  .bars i { border-radius: 3px 3px 1px 1px; }
</style>
