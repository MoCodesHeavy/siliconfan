<script lang="ts">
  import { onDestroy } from "svelte";
  import Sheet from "./Sheet.svelte";
  import { source, type Config } from "../lib/ipc";
  import { store } from "../lib/store.svelte";
  import { ui } from "../lib/ui.svelte";
  import { candidates, type Candidate, type Phase } from "../lib/correlate";
  import { startCpu, startGpu, startMem } from "../lib/load";

  // Seconds per phase, in order.
  const PLAN: [Phase["kind"], number][] = [["idle", 20], ["cpu", 30], ["idle", 15], ["gpu", 30], ["idle", 15], ["mem", 30]];
  const TOTAL = PLAN.reduce((a, [, s]) => a + s, 0);
  const NAMES = { idle: "Resting", cpu: "CPU load", gpu: "GPU load", mem: "Memory load" };

  let stage = $state<"intro" | "running" | "results">("intro");
  let elapsed = $state(0);
  let rows = $state<(Candidate & { label: string; on: boolean })[]>([]);
  let canvas: HTMLCanvasElement;
  let stopLoad: (() => void) | null = null;
  let timer: ReturnType<typeof setInterval> | null = null;
  let phases: Phase[] = [];
  let startT = 0;

  const current = $derived.by(() => {
    let acc = 0;
    for (const [k, s] of PLAN) { if (elapsed < acc + s) return k; acc += s; }
    return "idle";
  });

  function stopAll() {
    stopLoad?.(); stopLoad = null;
    if (timer) clearInterval(timer); timer = null;
  }
  onDestroy(stopAll);

  function begin(kind: Phase["kind"]) {
    stopLoad?.(); stopLoad = null;
    if (kind === "cpu") stopLoad = startCpu();
    else if (kind === "mem") stopLoad = startMem();
    else if (kind === "gpu") stopLoad = startGpu(canvas);
  }

  function start() {
    stage = "running"; elapsed = 0; startT = store.now; phases = [];
    let acc = 0;
    for (const [k, s] of PLAN) { phases.push({ kind: k, from: startT + acc, to: startT + acc + s }); acc += s; }
    begin(PLAN[0][0]);
    let last = PLAN[0][0];
    timer = setInterval(() => {
      elapsed++;
      if (elapsed >= TOTAL) return finish();
      if (current !== last) { last = current; begin(current); }
    }, 1000);
  }

  function cancel() {
    stopAll();
    stage = "intro";
  }

  function finish() {
    stopAll();
    // Only keys still shown under their raw name: named ones are already known.
    const series: Record<string, { t: number[]; v: number[] }> = {};
    for (const i of store.info.values()) {
      const key = i.id.startsWith("smc.") ? i.id.slice(4) : null;
      if (key && i.label === key) series[key] = store.series(i.id, startT);
    }
    rows = candidates(series, phases).map((c) => ({ ...c, label: c.suggested, on: false }));
    stage = "results";
  }

  async function save() {
    if (!ui.config) return;
    const names = { ...(ui.config.sensor_names ?? {}) };
    for (const r of rows.filter((r) => r.on)) names[r.key] = { label: r.label.trim() };
    const next: Config = { ...ui.config, sensor_names: names };
    try {
      await source().setConfig(next);
      ui.config = next;
      ui.toast(`Saved ${rows.filter((r) => r.on).length} sensor names`);
      ui.sheet = "sensors";
    } catch (e) {
      ui.toast(String(e), true);
    }
  }
</script>

<Sheet title="Identify sensors">
  <canvas bind:this={canvas} class="gpu" aria-hidden="true"></canvas>
  {#if stage === "intro"}
    <p>About {Math.round(TOTAL / 60)} minutes. SiliconFan rests, then loads the CPU, the GPU and memory in turn, and looks for SMC keys that rise and fall with each one. The fan may speed up and the app will be busy meanwhile.</p>
    <p class="dim">For clean results: plug in, close other busy apps, and leave the Mac alone until it finishes.</p>
    <button class="btn primary" onclick={start}>Start</button>
  {:else if stage === "running"}
    <p><b>{NAMES[current]}</b> · {TOTAL - elapsed} s left</p>
    <div class="meter"><div style="width:{(elapsed / TOTAL) * 100}%"></div></div>
    <button class="btn" onclick={cancel}>Cancel</button>
  {:else}
    {#if rows.length === 0}
      <p>Nothing clear enough — try again on AC power with other apps closed.</p>
    {:else}
      <p class="dim">Tick the names you trust. Nothing is saved until you press Save.</p>
      {#each rows as r (r.key)}
        <label class="row">
          <input type="checkbox" bind:checked={r.on} />
          <span class="mono key">{r.key}</span>
          <input class="name" bind:value={r.label} />
          <span class="dim num">r = {r.r.toFixed(2)}</span>
        </label>
      {/each}
    {/if}
  {/if}
  {#snippet footer()}
    {#if stage === "results"}
      <button class="btn" onclick={() => (stage = "intro")}>Run again</button>
      <button class="btn primary" disabled={!ui.canWrite || !rows.some((r) => r.on)} title={ui.canWrite ? "" : "Needs an administrator account"} onclick={save}>Save</button>
    {/if}
  {/snippet}
</Sheet>

<style>
  .gpu { position: fixed; width: 1px; height: 1px; opacity: 0; pointer-events: none; }
  .meter { height: 8px; border-radius: 9px; background: rgba(255, 255, 255, 0.12); overflow: hidden; margin: 10px 0 16px; }
  .meter div { height: 100%; background: var(--fan); }
  .row { display: grid; grid-template-columns: 24px 60px 1fr 70px; gap: 10px; align-items: center; padding: 5px 0; }
  .name { background: rgba(255, 255, 255, 0.08); border: 1px solid var(--hair); border-radius: 8px; color: var(--text); padding: 5px 8px; font: inherit; }
  .btn { border: 0; border-radius: 99px; padding: 7px 16px; cursor: pointer; background: rgba(255, 255, 255, 0.12); }
  .btn.primary { background: var(--fan); color: #062a24; font-weight: 600; }
  .btn:disabled { opacity: 0.45; cursor: not-allowed; }
</style>
