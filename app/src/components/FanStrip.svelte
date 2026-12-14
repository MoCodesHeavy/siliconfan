<script lang="ts">
  import LiveChart from "../lib/charts/LiveChart.svelte";
  import type { FanStatus } from "../lib/ipc";
  import { source } from "../lib/ipc";
  import { store } from "../lib/store.svelte";
  import { ui } from "../lib/ui.svelte";
  import { fmtRpm } from "../lib/format";
  import { R } from "../lib/roles";

  let { fans, windowS }: { fans: FanStatus[]; windowS: number } = $props();

  const actual = $derived(store.byRole(R.fanActual));
  const target = $derived(store.byRole(R.fanTarget));
  const mode = $derived(ui.config?.mode ?? "auto");
  /** Writes need the daemon up and an admin account. */
  const locked = $derived(!store.service.up || !ui.canWrite);
  const lockReason = $derived(!store.service.up ? "siliconfand isn't running" : "Needs an administrator account");

  async function setMode(m: "auto" | "custom") {
    if (!ui.config || m === mode) return;
    const next = { ...ui.config, mode: m };
    try {
      await source().setConfig(next);
      ui.config = next;
    } catch (e) {
      ui.toast(String(e), true);
    }
  }
  const rpm = (i: number) => (void store.tick, actual[i] ? store.latest(actual[i].id) : undefined);
</script>

{#if fans.length === 0}
  <!-- Only the daemon can say a Mac has no fan; before that we're down or still waiting. -->
  <div class="fan glass none">
    <span class="dim">{!store.service.up ? "siliconfand isn't running" : store.status.state === "monitor_only" ? store.status.reason : "Waiting for fan data…"}</span>
  </div>
{:else}
  {#each fans as f, i (f.index)}
    <div class="fan glass" class:stale={!store.service.up}>
      <div>
        <div class="lbl">Fan{fans.length > 1 ? ` ${i + 1}` : ""}</div>
        <div class="big num">
          {#if (rpm(i) ?? 0) < 50}Off{:else}{fmtRpm(rpm(i) ?? 0)}<small>rpm</small>{/if}
        </div>
        <div class="dim range num">{fmtRpm(f.min)}–{fmtRpm(f.max)} rpm</div>
      </div>
      {#if actual[i]}
        <LiveChart
          name={`Fan ${i + 1}`}
          series={[
            ...(target[i] ? [{ id: target[i].id, label: f.mode.mode === "apple" ? "Apple target" : "SiliconFan target", color: "--fan", unit: "rpm" as const, dashed: true }] : []),
            { id: actual[i].id, label: `Fan${fans.length > 1 ? ` ${i + 1}` : ""}`, color: "--fan", unit: "rpm" as const, fill: true },
          ]}
          {windowS}
          height={64}
          range={[0, f.max * 1.05]}
        />
      {:else}<div></div>{/if}
      <div class="ctl">
        {#if i === 0}
          <div class="capsule glass" title={locked ? lockReason : ""}>
            <button class:on={mode === "auto"} disabled={locked} onclick={() => setMode("auto")}>Auto</button>
            <button class:on={mode === "custom"} disabled={locked} onclick={() => setMode("custom")}>Custom</button>
          </div>
          <button class="link" onclick={() => (ui.sheet = "fans")}>Edit curves ›</button>
        {/if}
      </div>
    </div>
  {/each}
{/if}

<style>
  .fan { display: grid; grid-template-columns: 150px 1fr auto; gap: 16px; align-items: center; border-radius: 20px; padding: 10px 16px; min-width: 0; }
  .stale { opacity: 0.55; }
  .none { display: flex; justify-content: center; padding: 18px; }
  .lbl { color: var(--dim); font-size: 12px; font-weight: 600; }
  .big { font-size: 30px; font-weight: 700; letter-spacing: -0.03em; }
  .big small { font-size: 13px; color: var(--dim); font-weight: 500; margin-left: 3px; }
  .range { font-size: 11px; }
  .ctl { display: flex; flex-direction: column; gap: 8px; align-items: flex-end; }
</style>
