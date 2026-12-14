<script lang="ts">
  import { store } from "../lib/store.svelte";
  import { ui } from "../lib/ui.svelte";
  import { source } from "../lib/ipc";
  import { pillState, whyLine } from "../lib/why";

  const windows: [string, number][] = [["1 m", 60], ["5 m", 300], ["30 m", 1800], ["1 h", 3600]];
  const pill = $derived(pillState(store.service, store.status));
  const why = $derived(whyLine(store.fans, store.status, store.service));
  let clock = $state(Date.now());
  // Only while recording: the elapsed time is all it drives.
  $effect(() => {
    if (!ui.recording) return;
    clock = Date.now();
    const id = setInterval(() => (clock = Date.now()), 1000);
    return () => clearInterval(id);
  });
  const elapsed = $derived.by(() => {
    if (!ui.recording) return "";
    const s = Math.max(0, Math.floor((clock - ui.recording.since) / 1000));
    return `${String(Math.floor(s / 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`;
  });

  async function toggleRecord() {
    try {
      if (ui.recording) {
        const p = await source().stopRecording();
        ui.recording = null;
        ui.toast(`Saved ${p}`);
      } else {
        const dir = localStorage.getItem("sf.csvdir") ?? undefined;
        const p = await source().startRecording(dir);
        ui.recording = { path: p, since: Date.now() };
      }
    } catch (e) {
      ui.toast(String(e), true);
    }
  }
</script>

<div class="bar">
  <div class="capsule glass">
    {#each windows as [label, s] (s)}
      <button class:on={ui.windowS === s} onclick={() => (ui.windowS = s)}>{label}</button>
    {/each}
  </div>
  <button class="round glass rec" class:on={ui.recording} title={ui.recording ? `Recording to ${ui.recording.path}` : "Record to CSV"} onclick={toggleRecord}>●</button>
  {#if ui.recording}<span class="num recording">{elapsed}</span>{/if}
  <button class="round glass" title={store.paused ? "Resume" : "Pause"} onclick={() => (store.paused = !store.paused)}>{store.paused ? "▶" : "❚❚"}</button>
  <button class="round glass" title="Mini window" onclick={() => source().openMini().catch((e) => ui.toast(String(e), true))}>▭</button>
  <button class="round glass" title="Settings" onclick={() => (ui.sheet = "settings")}>⚙</button>
  <div class="pill glass {pill.kind}" title={why}>
    <i class="dot"></i><b>{pill.text}</b>{#if why !== pill.text}<span class="why">{why}</span>{/if}
  </div>
</div>

<style>
  .bar { display: flex; align-items: center; gap: 10px; padding: 2px 4px; }
  .rec { color: var(--dim); }
  .rec.on { color: var(--bad); }
  .recording { color: var(--bad); font-size: 12px; }
  /* A fixed width: the text changes every second (rpm, "lowering in N s"), and a pill sized to its
     text made the right-aligned pill jump. Even-width digits; a long line ends in "…" (full in the tooltip). */
  .pill { margin-left: auto; display: flex; align-items: center; gap: 8px; padding: 6px 14px; border-radius: 99px; flex: none; width: 440px; max-width: 62%; box-sizing: border-box; white-space: nowrap; overflow: hidden; font-variant-numeric: tabular-nums; }
  .why { color: var(--dim); overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  /* Static glow, no endless animation: every animated frame repaints the glass (CPU budget). */
  .dot { width: 8px; height: 8px; border-radius: 50%; background: var(--fan); flex: none; box-shadow: 0 0 8px var(--fan); }
  .siliconfan .dot { background: var(--mark); box-shadow: 0 0 8px var(--mark); }
  .monitor .dot { background: var(--dim); box-shadow: none; }
  .down .dot { background: var(--bad); box-shadow: 0 0 8px var(--bad); }
</style>
