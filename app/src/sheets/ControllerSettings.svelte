<script lang="ts">
  import type { Config, FanStatus } from "../lib/ipc";
  import { RANGE } from "../lib/curve-edit";
  import { fmtRpm } from "../lib/format";

  let { draft = $bindable(), fan, disabled }: { draft: Config; fan: FanStatus | undefined; disabled: boolean } = $props();

  const fields: { key: keyof Config; label: string; unit: string; def: number; help: string }[] = [
    { key: "poll_ms", label: "Sample rate", unit: "ms", def: 1000, help: "How often sensors are read and the fan is decided." },
    { key: "down_delay_s", label: "Ramp-down delay", unit: "s", def: 10, help: "Wait this long before lowering the fan, so it doesn't pump." },
    { key: "rewrite_threshold_rpm", label: "Rewrite threshold", unit: "rpm", def: 50, help: "Ignore target changes smaller than this." },
  ];
  function reset() {
    for (const f of fields) (draft[f.key] as number) = f.def;
  }
</script>

<div class="cs">
  <div class="ro dim num">
    {#if fan}Fan range {fmtRpm(fan.min)}–{fmtRpm(fan.max)} rpm · target {fmtRpm(fan.mode.mode === "manual" ? fan.mode.rpm : fan.apple_target ?? 0)} rpm · Apple's last target {fmtRpm(fan.apple_target ?? 0)} rpm{/if}
  </div>
  {#each fields as f (f.key)}
    <label class="row">
      <span class="name">{f.label}<small class="dim">{f.help}</small></span>
      <input type="number" class="num" min={RANGE[f.key][0]} max={RANGE[f.key][1]} {disabled}
        value={draft[f.key] as number} oninput={(e) => ((draft[f.key] as number) = Number((e.target as HTMLInputElement).value))} />
      <span class="dim u">{f.unit}</span>
      <span class="dim rng num">{RANGE[f.key][0]}–{RANGE[f.key][1]} · default {f.def}</span>
    </label>
  {/each}
  <button class="link" {disabled} onclick={reset}>Reset to defaults</button>
  <div class="always">
    <b>Always on</b>
    <ul class="dim">
      <li>Auto: Apple has full control. Custom: SiliconFan holds the fan on your curves and never lets it stop.</li>
      <li>A sensor that stops reading sends the fan to full speed.</li>
      <li>Apple gets the fan back whenever SiliconFan stops, crashes or is removed.</li>
    </ul>
  </div>
</div>

<style>
  .cs { display: flex; flex-direction: column; gap: 8px; }
  .ro { font-size: 12px; }
  .row { display: grid; grid-template-columns: 1fr 90px 40px 130px; gap: 10px; align-items: center; }
  .name { display: flex; flex-direction: column; }
  .name small { font-size: 11px; }
  input { background: rgba(255, 255, 255, 0.08); border: 1px solid var(--hair); border-radius: 8px; color: var(--text); padding: 5px 8px; font: inherit; }
  .u, .rng { font-size: 11px; }
  .always { margin-top: 6px; padding: 10px 12px; border-radius: 12px; background: rgba(255, 255, 255, 0.05); }
  .always ul { margin: 4px 0 0; padding-left: 18px; font-size: 12px; }
</style>
