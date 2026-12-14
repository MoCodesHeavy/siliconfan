<script lang="ts">
  import { shownSensors } from "../lib/sensors";
  import Sheet from "./Sheet.svelte";
  import CurveEditor from "./CurveEditor.svelte";
  import ControllerSettings from "./ControllerSettings.svelte";
  import { source, type Config, type CurveState } from "../lib/ipc";
  import { store } from "../lib/store.svelte";
  import { ui } from "../lib/ui.svelte";
  import { appleCurve, validateDraft } from "../lib/curve-edit";
  import { R } from "../lib/roles";
  import { fmtNum, fmtRpm } from "../lib/format";
  import { winner } from "../lib/why";

  const clone = (c: Config | null) => (c ? (JSON.parse(JSON.stringify(c)) as Config) : null);
  let draft = $state(clone(ui.config));
  let sel = $state(0);
  let saving = $state(false);

  const fan = $derived(store.fans[0]);
  const yRange = $derived<[number, number]>(fan ? [fan.min, fan.max] : [1200, 7200]);
  const dirty = $derived(JSON.stringify(draft) !== JSON.stringify(ui.config));
  const error = $derived(draft ? validateDraft(draft) : null);
  const curve = $derived(draft?.curves[sel]);
  const inputs = $derived(shownSensors(store.info.values(), draft?.curves.map((c) => c.input) ?? []).filter((i) => ["temperature", "power", "load", "current", "clock"].includes(i.group))
    .sort((a, b) => (a.role ? 0 : 1) - (b.role ? 0 : 1) || a.label.localeCompare(b.label)));
  const winning = $derived(fan ? winner(fan.decision) : null);

  function curveState(name: string): CurveState | undefined {
    return fan?.decision.per_curve.find(([n]) => n === name)?.[1];
  }
  const missing = (input: string) => !store.info.has(input);
  /** What Apple did with this input over the last hour (seconds Apple drove the fan). */
  function appleDots(input: string) {
    void store.tick;
    const target = store.byRole(R.fanTarget)[0]?.id, ctl = store.byRole(R.fanControlling)[0]?.id;
    if (!target) return [];
    const since = store.now - 3600;
    return appleCurve(store.series(input, since), store.series(target, since), ctl ? store.series(ctl, since) : { t: [], v: [] });
  }
  const liveX = (input: string) => (void store.tick, store.latest(input));

  function addCurve() {
    if (!draft) return;
    let n = draft.curves.length + 1;
    while (draft.curves.some((c) => c.name === `curve ${n}`)) n++;
    const input = store.byRole("power.heatpipe")[0]?.id ?? inputs[0]?.id ?? "";
    draft.curves.push({ name: `curve ${n}`, input, points: [[10, yRange[0]], [25, Math.round(yRange[1] * 0.8)]], enabled: true });
    sel = draft.curves.length - 1;
  }
  function deleteCurve(i: number) {
    if (!draft) return;
    draft.curves.splice(i, 1);
    sel = Math.max(0, Math.min(sel, draft.curves.length - 1));
  }
  async function apply() {
    if (!draft || error) return;
    saving = true;
    try {
      await source().setConfig(clone(draft)!);
      ui.config = clone(draft);
      ui.toast("Fan settings applied");
    } catch (e) {
      ui.toast(String(e), true);
    } finally {
      saving = false;
    }
  }
  /** Auto: Apple drives the fan, so the editor shows Apple's curve and yours is read-only. */
  const appleMode = $derived(ui.config?.mode === "auto");
  const editable = $derived(ui.canWrite && !appleMode);
  const lockedTitle = $derived(ui.canWrite ? (error ?? "") : "Needs an administrator account");
</script>

<Sheet title="Fans" wide>
  {#if !draft}
    <p class="dim">Waiting for siliconfand…</p>
  {:else}
    {#if appleMode}
      <p class="applemode">Apple is in control (Auto). The graph shows Apple's curve from the last hour — read-only, since Apple's
        fan logic can be watched but not changed. Your curves are shown faintly; switch to <b>Custom</b> to use and edit them.</p>
    {/if}
    <div class="cols">
      <div class="list">
        <div class="sec">Curves <span class="dim">(highest wins)</span></div>
        {#each draft.curves as c, i (i)}
          {@const st = curveState(c.name)}
          <div class="row" class:on={i === sel} class:win={winning === c.name && fan?.mode.mode === "manual"} onclick={() => (sel = i)} role="button" tabindex="0" onkeydown={(e) => e.key === "Enter" && (sel = i)}>
            <input type="checkbox" bind:checked={c.enabled} disabled={!editable} onclick={(e) => e.stopPropagation()} aria-label="Enabled" />
            <span class="nm">{c.name}</span>
            {#if missing(c.input)}<span class="tag">sensor missing</span>
            {:else if !c.enabled}<span class="dim st">off</span>
            {:else if st?.state === "active"}<b class="num st">{fmtRpm(st.rpm)}</b>
            {:else if st?.state === "lost"}<span class="tag bad">lost → full fan</span>
            {:else}<span class="dim st">—</span>{/if}
          </div>
        {/each}
        <button class="link add" disabled={!editable} onclick={addCurve}>+ add curve</button>
      </div>
      <div class="detail">
        {#if curve}
          <div class="fields">
            <label>Name <input bind:value={curve.name} disabled={!editable} /></label>
            <label>Reacts to
              <select bind:value={curve.input} disabled={!editable}>
                {#if missing(curve.input)}<option value={curve.input}>{curve.input} (missing)</option>{/if}
                {#each inputs as m (m.id)}<option value={m.id}>{m.label}</option>{/each}
              </select>
            </label>
            <button class="link" disabled={!editable} onclick={() => deleteCurve(sel)}>Delete</button>
          </div>
          {@const st = curveState(curve.name)}
          {@const x = liveX(curve.input)}
          <CurveEditor
            points={curve.points}
            onchange={(p) => (curve.points = p)}
            {yRange}
            unit={store.info.get(curve.input)?.unit}
            live={x !== undefined ? { x, y: appleMode ? (fan?.apple_target ?? yRange[0]) : st?.state === "active" ? st.rpm : yRange[0] } : undefined}
            {appleMode}
            apple={fan?.mode.mode === "apple" ? (fan.apple_target ?? undefined) : undefined}
            appleDots={appleDots(curve.input)}
            disabled={!editable}
          />
          {#if x !== undefined}<p class="dim now">Input now: {fmtNum(x, store.info.get(curve.input)?.unit ?? "watt")}</p>{/if}
        {/if}
      </div>
    </div>
    <h3>Controller</h3>
    <ControllerSettings bind:draft {fan} disabled={!ui.canWrite} />
  {/if}
  {#snippet footer()}
    {#if error}<span class="err">{error}</span>{/if}
    <button class="btn" disabled={!dirty} onclick={() => (draft = clone(ui.config))}>Revert</button>
    <button class="btn primary" disabled={!ui.canWrite || !dirty || !!error || saving} title={lockedTitle} onclick={apply}>Apply</button>
  {/snippet}
</Sheet>

<style>
  .applemode { margin: 0 0 10px; padding: 8px 12px; border-radius: 12px; background: rgba(255, 255, 255, 0.06); font-size: 12px; }
  .cols { display: grid; grid-template-columns: 250px 1fr; gap: 16px; }
  .sec { font-size: 11px; font-weight: 600; color: var(--dim); margin-bottom: 4px; }
  .row { display: flex; align-items: center; gap: 8px; padding: 7px 9px; border-radius: 10px; cursor: pointer; }
  .row.on { background: rgba(255, 255, 255, 0.12); box-shadow: inset 0 1px 0 var(--edge); }
  .row.win .nm { color: var(--mark); font-weight: 600; }
  .nm { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tag.bad { background: rgba(255, 90, 90, 0.2); color: var(--bad); }
  .add { padding: 8px 9px; }
  .fields { display: flex; gap: 12px; align-items: end; margin-bottom: 6px; flex-wrap: wrap; }
  .fields label { display: flex; flex-direction: column; font-size: 11px; color: var(--dim); gap: 3px; }
  input, select { background: rgba(255, 255, 255, 0.08); border: 1px solid var(--hair); border-radius: 8px; color: var(--text); padding: 5px 8px; font: inherit; }
  select { max-width: 260px; }
  .now { font-size: 12px; margin: 0; }
  h3 { font-size: 14px; margin: 18px 0 8px; }
  .btn { border: 0; border-radius: 99px; padding: 7px 16px; cursor: pointer; background: rgba(255, 255, 255, 0.12); }
  .btn.primary { background: var(--fan); color: #062a24; font-weight: 600; }
  .btn:disabled { opacity: 0.45; cursor: not-allowed; }
  .err { color: var(--bad); font-size: 12px; margin-right: auto; }
</style>
