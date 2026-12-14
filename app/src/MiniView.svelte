<script lang="ts">
  // The floating mini window: three live numbers with 60 s sparklines and who drives the fan.
  import "./styles/theme.css";
  import "./styles/glass.css";
  import { boot } from "./lib/boot";
  import { inTauri } from "./lib/ipc";
  import { store } from "./lib/store.svelte";
  import { miniRows, startPosition } from "./lib/mini";
  import { sparkPoints } from "./lib/spark";
  import { pillState } from "./lib/why";
  import { applyGlass, watchGlass, applySeeThrough, applyTheme, glassSetting, watchSystemTheme } from "./lib/theme";

  applyTheme();
  applyGlass();
  watchGlass();
  watchSystemTheme();
  const src = boot();
  src.glassBackend().then(applySeeThrough).catch(() => applySeeThrough("none"));
  src.setGlassStyle(glassSetting()).catch(() => {});

  const id = (role: string) => store.byRole(role)[0]?.id;
  const rows = $derived.by(() => {
    void store.tick;
    return miniRows((r) => {
      const i = id(r);
      return i ? store.latest(i) : undefined;
    }, store.service.up);
  });
  const spark = (role: string) => {
    void store.tick;
    const i = id(role);
    return i && store.service.up ? sparkPoints(store.series(i, store.now - 60).v, 120, 24) : "";
  };
  const pill = $derived(pillState(store.service, store.status));

  const POS = "sf.mini.pos";
  if (inTauri()) {
    import("@tauri-apps/api/window").then(async ({ getCurrentWindow, availableMonitors, PhysicalPosition }) => {
      const win = getCurrentWindow();
      // Where it was last left, unless that spot is off every monitor now. (Wayland compositors
      // place windows themselves and ignore this; KWin remembers nothing for us either.)
      const place = async () => {
        let saved: { x: number; y: number } | null = null;
        try { saved = JSON.parse(localStorage.getItem(POS) ?? "null"); } catch { /* bad value: default corner */ }
        const mons = (await availableMonitors()).map((m) => ({ x: m.position.x, y: m.position.y, w: m.size.width, h: m.size.height }));
        const size = await win.outerSize();
        const p = startPosition(saved, mons, { w: size.width, h: size.height });
        await win.setPosition(new PhysicalPosition(p.x, p.y));
      };
      document.addEventListener("visibilitychange", () => { if (!document.hidden) place().catch(() => {}); });
      win.onMoved(({ payload }) => localStorage.setItem(POS, JSON.stringify({ x: payload.x, y: payload.y })));
    });
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="mini glass {pill.kind}" data-tauri-drag-region ondblclick={() => src.openMain()} title={`${pill.text} · double-click to open SiliconFan`}>
  {#each rows as r (r.role)}
    <div class="row" data-tauri-drag-region>
      <span class="label" data-tauri-drag-region>{r.label}</span>
      <b class="num" data-tauri-drag-region>{r.value}</b>
      <svg viewBox="0 0 120 24" class="spark" data-tauri-drag-region><polyline points={spark(r.role)} /></svg>
    </div>
  {/each}
  <i class="dot" title={pill.text}></i>
</div>

<style>
  :global(body) { margin: 0; overflow: hidden; }
  .mini { position: fixed; inset: 0; border-radius: 18px; padding: 14px 18px; display: grid; gap: 6px; align-content: center; cursor: default; user-select: none; }
  .row { display: grid; grid-template-columns: 62px 1fr 120px; align-items: center; gap: 10px; }
  .label { color: var(--dim); font-size: 12px; font-weight: 600; }
  .num { font-size: 15px; }
  .spark { width: 120px; height: 24px; }
  .spark polyline { fill: none; stroke: var(--fan); stroke-width: 1.4; }
  .dot { position: absolute; top: 10px; right: 12px; width: 8px; height: 8px; border-radius: 50%; background: var(--fan); box-shadow: 0 0 8px var(--fan); }
  .siliconfan .dot { background: var(--mark); box-shadow: 0 0 8px var(--mark); }
  .monitor .dot { background: var(--dim); box-shadow: none; }
  .down .dot { background: var(--bad); box-shadow: 0 0 8px var(--bad); }
</style>
