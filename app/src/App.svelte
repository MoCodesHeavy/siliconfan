<script lang="ts">
  import { menubarItems } from "./lib/menubar";
  import "./styles/theme.css";
  import "./styles/glass.css";
  import Sidebar from "./components/Sidebar.svelte";
  import Toolbar from "./components/Toolbar.svelte";
  import ChartPanel from "./components/ChartPanel.svelte";
  import FanStrip from "./components/FanStrip.svelte";
  import Tooltip from "./components/Tooltip.svelte";
  import Toast from "./components/Toast.svelte";
  import FansSheet from "./sheets/FansSheet.svelte";
  import SensorsSheet from "./sheets/SensorsSheet.svelte";
  import SettingsSheet from "./sheets/SettingsSheet.svelte";
  import type { SeriesSpec } from "./lib/charts/sync.svelte";
  import { boot } from "./lib/boot";
  import { inTauri } from "./lib/ipc";
  import { closeSetting, minimizeSetting, onClose, onMinimize } from "./lib/window-behavior";
  import { store } from "./lib/store.svelte";
  import { ui } from "./lib/ui.svelte";
  import { fanEvents } from "./lib/marks";
  import { R } from "./lib/roles";
  import { applyGlass, watchGlass, applySeeThrough, applyTheme, glassSetting, watchSystemTheme } from "./lib/theme";
  import { smcReason } from "./lib/sensors";
  import IdentifySheet from "./sheets/IdentifySheet.svelte";

  applyTheme();
  applyGlass();
  watchGlass();
  watchSystemTheme();
  const src = boot();
  src.onConfig((c) => (ui.config = c)); // changed from the tray
  src.onToast((t) => ui.toast(t.text, t.error));
  src.setMinimizeTo(minimizeSetting()).catch(() => {});

  // Config and write permission whenever the service (re)appears.
  $effect(() => {
    if (!store.service.up) return;
    src.getConfig().then((c) => (ui.config = c)).catch(() => {});
    src.canWrite().then((w) => (ui.canWrite = w)).catch(() => (ui.canWrite = false));
  });

  const marks = $derived.by(() => {
    void store.tick;
    const id = store.byRole(R.fanControlling)[0]?.id;
    if (!id) return [];
    const s = store.series(id, store.now - ui.windowS - 1);
    return fanEvents(s.t, s.v);
  });

  document.addEventListener("visibilitychange", () => (ui.hidden = document.hidden));

  // Real glass: see-through only when KWin blurs the desktop behind the window.
  src.glassBackend().then(applySeeThrough).catch(() => applySeeThrough("none"));
  src.setGlassStyle(glassSetting()).catch(() => {});
  src.setMenubarItems(menubarItems()).catch(() => {}); // the tray starts with the defaults

  if (inTauri()) {
    import("@tauri-apps/api/window").then(({ getCurrentWindow }) => {
      const win = getCurrentWindow();
      win.onCloseRequested(async (e) => {
        e.preventDefault(); // we decide: hide to the tray, or quit through Rust (which ends the tray too)
        const act = onClose(closeSetting(), !!ui.recording);
        if (act === "hide") return void src.hideMain();
        if (act === "confirm-quit") {
          if (!confirm("Stop recording and quit?")) return;
          await src.stopRecording().catch(() => {});
          ui.recording = null;
        }
        await src.quitApp();
      });
      // "Minimize to: Mini window": swap the minimized main window for the mini one.
      win.onResized(async () => {
        if (onMinimize(minimizeSetting()) !== "mini" || !(await win.isMinimized())) return;
        await win.unminimize();
        await src.openMini();
      });
    });
  }

  const sensorsMissing = $derived(smcReason(store.system));
  const pinColors = ["--ane", "--dram", "--mem", "--gpu"];
  /** Sensors pinned from the Sensors sheet, for the chart matching their unit. */
  const pinned = (unit: string): SeriesSpec[] =>
    ui.pins
      .map((id) => store.info.get(id))
      .filter((i) => i && i.unit === unit && !i.role?.match(/^(power\.(system|heatpipe)|temp\.max|clock\.cluster)/))
      .map((i, k) => ({ id: i!.id, label: i!.label, color: pinColors[k % pinColors.length], unit: i!.unit }));
</script>

<div class="win">
  <Sidebar />
  <main>
    <Toolbar />
    <ChartPanel
      title="Power"
      unit="watt"
      {marks}
      extra={pinned("watt")}
      wants={[
        { role: R.powerSystem, label: "System", color: "--pwr", fill: true },
        { role: R.powerHeatpipe, label: "Heatpipe", color: "--hp" },
        { role: R.powerCpu, label: store.byRole(R.powerCpu)[0]?.label.includes("Neural Engine") ? "CPU + ANE" : "CPU", color: "--cpu", missing: sensorsMissing },
        { role: R.powerGpu, label: "GPU", color: "--gpu", missing: sensorsMissing },
        { role: R.powerAne, label: "ANE", color: "--ane", missing: sensorsMissing },
        { role: R.powerDram, label: "DRAM", color: "--dram", missing: sensorsMissing },
      ]}
    />
    <ChartPanel
      title="Clocks"
      unit="mhz"
      {marks}
      extra={pinned("mhz")}
      wants={[
        { role: R.clockP, label: store.system?.clusters.find((c) => c.core_type === "performance")?.name ?? "Performance", color: "--cpu", fill: true },
        { role: R.clockE, label: store.system?.clusters.find((c) => c.core_type === "efficiency")?.name ?? "Efficiency", color: "--ecpu" },
        { role: R.clockGpu, label: "GPU", color: "--gpu" },
      ]}
    />
    <ChartPanel
      title="Temperature"
      unit="celsius"
      {marks}
      extra={pinned("celsius")}
      wants={[
        { role: R.tempMax, label: "Hottest sensor", color: "--tmp", fill: true },
        { role: R.cpuDie, label: "CPU die", color: "--cpu", missing: sensorsMissing },
        { role: R.gpuDie, label: "GPU die", color: "--gpu", missing: sensorsMissing },
      ]}
    />
    <ChartPanel
      title="GPU"
      unit="percent"
      {marks}
      wants={[{ role: R.loadGpu, label: "Usage", color: "--gpu", fill: true, missing: "daemon can't trace the GPU" }]}
    />
    {#if !store.byRole(R.aneLoad).length && store.byRole(R.aneTraffic).length}
      <!-- macOS: no ANE load %, so its memory traffic over time (0 when idle). -->
      <ChartPanel
        title="Neural Engine"
        unit="bytes_per_second"
        {marks}
        wants={[{ role: R.aneTraffic, label: "Memory traffic", color: "--ane", fill: true }]}
      />
    {:else}
      <ChartPanel
        title="Neural Engine"
        unit="percent"
        {marks}
        wants={[{ role: R.aneLoad, label: "Load", color: "--ane", fill: true, missing: "driver not loaded" }]}
      />
    {/if}
    {#if store.byRole(R.memBandwidth).length}
      <ChartPanel
        title="Memory bandwidth"
        unit="bytes_per_second"
        {marks}
        wants={[{ role: R.memBandwidth, label: "DRAM read + write", color: "--mem", fill: true }]}
      />
    {/if}
    <FanStrip fans={store.fans} windowS={ui.windowS} />
  </main>
</div>
<Tooltip />
<Toast />
{#if ui.sheet === "fans"}<FansSheet />{:else if ui.sheet === "sensors"}<SensorsSheet />{:else if ui.sheet === "settings"}<SettingsSheet />{:else if ui.sheet === "identify"}<IdentifySheet />{/if}

<style>
  .win {
    /* The window itself is the outer glass (KWin blur, or the flat solid colour). */
    position: fixed; inset: 0; padding: 12px;
    display: grid; grid-template-columns: 300px 1fr; gap: 10px; min-height: 0;
  }
  main { display: flex; flex-direction: column; gap: 10px; min-width: 0; min-height: 0; overflow-y: auto; }
</style>
