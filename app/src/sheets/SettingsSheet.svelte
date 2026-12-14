<script lang="ts">
  import { source } from "../lib/ipc";
  import Sheet from "./Sheet.svelte";
  import { store } from "../lib/store.svelte";
  import { addItem, BUILTIN, matches, menubarItems, moveItem, removeItem, saveMenubarItems } from "../lib/menubar";
  import { closeSetting, minimizeSetting, type CloseSetting, type MinimizeSetting } from "../lib/window-behavior";
  import { applyGlass, applyTheme, glassOpacity, glassSetting, type GlassSetting, type ThemeSetting } from "../lib/theme";

  let theme = $state<ThemeSetting>((localStorage.getItem("sf.theme") as ThemeSetting) ?? "system");
  let glass = $state<GlassSetting>(glassSetting());
  let opacity = $state(glassOpacity());
  let csv = $state(localStorage.getItem("sf.csvdir") ?? "~/Documents/SiliconFan");

  $effect(() => { localStorage.setItem("sf.theme", theme); applyTheme(theme); });
  $effect(() => {
    localStorage.setItem("sf.glass", glass);
    applyGlass();
    source().setGlassStyle(glass).catch(() => {});
  });
  $effect(() => { localStorage.setItem("sf.glassOpacity", String(opacity)); applyGlass(); });
  $effect(() => localStorage.setItem("sf.csvdir", csv));
  // Menu bar (macOS): which values sit in the menu bar, each with its own bar.
  const isMac = navigator.userAgent.includes("Mac");
  let bar = $state<string[]>(menubarItems());
  let query = $state("");
  const found = $derived(matches([...store.info.values()], query, bar));
  const labelOf = (id: string) => BUILTIN[id] ?? store.info.get(id)?.label ?? id;
  $effect(() => {
    saveMenubarItems(bar);
    source().setMenubarItems($state.snapshot(bar)).catch(() => {});
  });
  let close = $state<CloseSetting>(closeSetting());
  let minimize = $state<MinimizeSetting>(minimizeSetting());
  $effect(() => localStorage.setItem("sf.close", close));
  $effect(() => {
    localStorage.setItem("sf.minimize", minimize);
    source().setMinimizeTo(minimize).catch(() => {});
  });
</script>

<Sheet title="Settings">
  <div class="grid">
    <span>Appearance</span>
    <div class="capsule glass">
      {#each ["system", "light", "dark"] as t (t)}<button class:on={theme === t} onclick={() => (theme = t as ThemeSetting)}>{t[0].toUpperCase() + t.slice(1)}</button>{/each}
    </div>
    <span>Glass</span>
    <div>
      <div class="capsule glass">
        <button class:on={glass === "clear"} onclick={() => (glass = "clear")}>Clear</button>
        <button class:on={glass === "tinted"} onclick={() => (glass = "tinted")}>Tinted</button>
      </div>
      <p class="dim small">Clear shows your desktop through the glass. Tinted darkens (or lightens) the glass so text stays easy to read over a busy or bright wallpaper.</p>
      <label class="opacity">
        <span class="dim small">Opacity</span>
        <input type="range" min="0" max="100" step="5" bind:value={opacity} aria-label="Glass opacity" />
        <span class="small num">{opacity} %</span>
      </label>
      <p class="dim small">Fills the see-through window behind everything: raise it when windows behind SiliconFan (a terminal, say) make it hard to read. 100 % is solid.</p>
    </div>
    {#if isMac}
      <span>Menu bar</span>
      <div>
        <ol class="items">
          {#each bar as id, i (id)}
            <li class="glass">
              <span class="name">{labelOf(id)}</span>
              <button class="link" title="Move left" disabled={i === 0} onclick={() => (bar = moveItem(bar, i, -1))}>←</button>
              <button class="link" title="Move right" disabled={i === bar.length - 1} onclick={() => (bar = moveItem(bar, i, 1))}>→</button>
              <button class="link" title="Remove" disabled={bar.length === 1} onclick={() => (bar = removeItem(bar, i))}>✕</button>
            </li>
          {/each}
        </ol>
        <input class="search" placeholder="Add a sensor: type a name, e.g. GPU, battery, SSD…" bind:value={query} />
        {#if found.length}
          <ul class="found glass">
            {#each found as m (m.id)}
              <li><button class="link" onclick={() => { bar = addItem(bar, m.id); query = ""; }}>{m.label} <span class="dim">· {m.id}</span></button></li>
            {/each}
          </ul>
        {/if}
        <p class="dim small">Left to right as in the menu bar; each value gets its own coloured bar. Click the menu-bar item for a key with each bar's scale.
          {#each Object.keys(BUILTIN) as b (b)}{#if !bar.includes(b)} <button class="link" onclick={() => (bar = addItem(bar, b))}>+ {BUILTIN[b]}</button>{/if}{/each}
        </p>
      </div>
    {/if}
    <span>When closed</span>
    <div>
      <div class="capsule glass">
        <button class:on={close === "tray"} onclick={() => (close = "tray")}>Keep in tray</button>
        <button class:on={close === "quit"} onclick={() => (close = "quit")}>Quit</button>
      </div>
      <p class="dim small">Keep in tray leaves SiliconFan running (and recording) in the tray; Quit there ends it. The fan service runs either way.</p>
    </div>
    <span>Minimize to</span>
    <div class="capsule glass">
      <button class:on={minimize === "taskbar"} onclick={() => (minimize = "taskbar")}>Taskbar</button>
      <button class:on={minimize === "mini"} onclick={() => (minimize = "mini")}>Mini window</button>
    </div>
    <span>CSV folder</span>
    <input bind:value={csv} />
    <span>About</span>
    <div class="dim small">
      SiliconFan 0.1.0 · socket /run/siliconfan/siliconfan.sock · service {store.service.up ? "running" : `not running${store.service.reason ? ` (${store.service.reason})` : ""}`}
    </div>
  </div>
</Sheet>

<style>
  .grid { display: grid; grid-template-columns: 120px 1fr; gap: 16px 14px; align-items: start; }
  .grid > span { padding-top: 6px; color: var(--dim); font-weight: 600; font-size: 12px; }
  .small { font-size: 12px; margin: 6px 0 0; }
  .items { list-style: none; padding: 0; margin: 0 0 8px; display: flex; flex-wrap: wrap; gap: 6px; }
  .items li { display: inline-flex; align-items: center; gap: 6px; padding: 4px 10px; border-radius: 99px; }
  .items .name { font-size: 12px; }
  .items button:disabled { opacity: 0.3; cursor: default; }
  .search { width: 100%; max-width: 360px; }
  .found { list-style: none; margin: 6px 0 0; padding: 6px 10px; border-radius: 12px; max-width: 360px; }
  .found li { padding: 3px 0; }
  .found .link { text-align: left; color: var(--text); }
  .opacity { display: flex; align-items: center; gap: 10px; margin-top: 10px; }
  .opacity .small { margin: 0; }
  .opacity input { flex: 1; max-width: 220px; accent-color: var(--fan); }
  .opacity .num { width: 40px; text-align: right; font-variant-numeric: tabular-nums; }
  input { background: rgba(255, 255, 255, 0.08); border: 1px solid var(--hair); border-radius: 8px; color: var(--text); padding: 6px 8px; font: inherit; }
</style>
