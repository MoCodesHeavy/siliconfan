<script lang="ts">
  import { ANE_STRIP_FULL_BYTES_PER_S, aneHeadline, anePower } from "../lib/ane";
  import { aneLine, gpuLine, jobsPerSecond } from "../lib/accel";
  import UsageStrip from "./UsageStrip.svelte";
  import ChipCard from "./ChipCard.svelte";
  import ClusterBlock from "./ClusterBlock.svelte";
  import { store } from "../lib/store.svelte";
  import { ui } from "../lib/ui.svelte";
  import { fmtNum } from "../lib/format";
  import { R } from "../lib/roles";
  import { shownSensors } from "../lib/sensors";

  const idOf = (role: string) => store.byRole(role)[0]?.id;
  const val = (role: string) => {
    void store.tick;
    const id = idOf(role);
    return id ? store.latest(id) : undefined;
  };
  const aneJobsPerS = $derived.by(() => {
    void store.tick;
    const id = idOf(R.aneJobs);
    return id ? jobsPerSecond(store.series(id, store.now - 5)) : undefined;
  });
  const sys = $derived(store.system);
  const memUsed = $derived(val(R.memUsed));
  const memTotal = $derived(sys?.memory.total_bytes ?? val(R.memTotal));
  const bandwidth = $derived(val(R.memBandwidth));
  const peakGbs = $derived(sys?.memory.peak_gbs ?? undefined);
  const power = [
    { role: R.powerSystem, label: "Whole system", color: "--pwr" },
    { role: R.powerHeatpipe, label: "Heatpipe (SoC)", color: "--hp" },
    { role: R.powerAcIn, label: "Charger in", color: "--ane" },
  ];
</script>

<aside class="side glass">
  <ChipCard />
  {#each sys?.clusters ?? [] as c, i (i)}
    <ClusterBlock cluster={c} index={i} />
  {/each}
  {#if sys?.gpu}
    {@const load = val(R.loadGpu)}
    <div class="blk" class:off={load === undefined}>
      <div class="h">
        <span><i class="sw" style="background:var(--gpu)"></i>GPU{sys.gpu.generation ? ` · ${sys.gpu.generation}` : ""}</span>
        {#if load !== undefined}<b class="num">{fmtNum(load, "percent")}</b>{:else}<span class="tag">usage needs the daemon</span>{/if}
      </div>
      <div class="s mono">{gpuLine(sys.gpu.cores, val(R.gpuDie), val(R.powerGpu))}{#if val(R.clockGpu) !== undefined}{` · ${fmtNum(val(R.clockGpu), "mhz")}`}{/if}</div>
      <UsageStrip id={idOf(R.loadGpu)} color="--gpu" />
    </div>
  {/if}
  {#if sys?.ane}
    {@const traffic = val(R.aneTraffic)}
    {@const ane = aneHeadline(val(R.aneLoad), traffic)}
    {@const watts = anePower(val(R.powerAne), store.byRole(R.powerCpu)[0]?.label)}
    <div class="blk" class:off={ane.value === undefined}>
      <div class="h">
        <span><i class="sw" style="background:var(--ane)"></i>Neural Engine</span>
        {#if ane.value}<b class="num">{ane.value}</b>{:else}<span class="tag">{ane.tag}</span>{/if}
      </div>
      <div class="s mono">{aneLine(sys.ane.cores, sys.ane.tops, aneJobsPerS)}{#if traffic !== undefined}{` · ${fmtNum(traffic, "bytes_per_second")}`}{/if}{#if watts}{` · ${watts}`}{/if}</div>
      <!-- macOS has no ANE load %: the strip shows its memory traffic instead. -->
      {#if idOf(R.aneLoad) || traffic === undefined}
        <UsageStrip id={idOf(R.aneLoad)} color="--ane" />
      {:else}
        <UsageStrip id={idOf(R.aneTraffic)} color="--ane" full={ANE_STRIP_FULL_BYTES_PER_S} scale="20 GB/s memory traffic" />
      {/if}
    </div>
  {/if}
  <div class="blk">
    <div class="h"><span><i class="sw" style="background:var(--mem)"></i>Unified memory</span><b class="num">{fmtNum(memUsed, "bytes").replace(" GB", "")} / {fmtNum(memTotal, "bytes")}</b></div>
    {#if sys?.memory.kind}<div class="s mono">{sys.memory.kind}{sys.memory.bus_bits ? ` · ${sys.memory.bus_bits}-bit` : ""}{sys.memory.peak_gbs ? ` · ${sys.memory.peak_gbs} GB/s peak` : ""}</div>{/if}
    <div class="meter"><div style="width:{memUsed && memTotal ? (memUsed / memTotal) * 100 : 0}%"></div></div>
    {#if bandwidth !== undefined}
      <div class="s mono">bandwidth {fmtNum(bandwidth, "bytes_per_second")}{peakGbs ? ` of ${peakGbs} GB/s peak` : ""}</div>
      <UsageStrip id={idOf(R.memBandwidth)} color="--mem" full={(peakGbs ?? 100) * 1e9} scale="{peakGbs ?? 100} GB/s" />
    {:else}
      <div class="s off-line">bandwidth <span class="tag">not available on this system</span></div>
    {/if}
  </div>
  <div class="sec">Power (SMC)</div>
  {#each power as p (p.role)}
    {#if store.byRole(p.role).length}
      <div class="it"><span><i class="sw" style="background:var({p.color})"></i>{p.label}</span><b class="num">{fmtNum(val(p.role), "watt")}</b></div>
    {/if}
  {/each}
  <button class="link more" onclick={() => (ui.sheet = "sensors")}>All sensors ({shownSensors(store.info.values(), ui.pins).length}) ›</button>
</aside>

<style>
  .side { border-radius: 18px; padding: 12px 10px; display: flex; flex-direction: column; gap: 2px; overflow-y: auto; min-height: 0; }
  .blk { padding: 7px 9px; border-radius: 12px; }
  .blk.off { opacity: 0.55; }
  .h, .it { display: flex; justify-content: space-between; align-items: center; white-space: nowrap; gap: 8px; }
  .it { padding: 6px 9px; }
  .s { font-size: 10.5px; color: var(--dim); white-space: nowrap; }
  .off-line { margin-top: 3px; opacity: 0.6; }
  .sec { font-size: 11px; font-weight: 600; color: var(--dim); padding: 10px 9px 2px; }
  .meter { margin: 5px 0 2px; height: 6px; border-radius: 9px; background: rgba(255, 255, 255, 0.12); overflow: hidden; }
  .meter div { height: 100%; border-radius: 9px; background: var(--mem); }
  .more { margin-top: auto; padding: 8px 9px; text-align: left; }
</style>
