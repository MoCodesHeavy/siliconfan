<script lang="ts">
  import uPlot from "uplot";
  import "uplot/dist/uPlot.min.css";
  import { onDestroy, onMount } from "svelte";
  import { store } from "../store.svelte";
  import { ui } from "../ui.svelte";
  import type { FanEvent } from "../marks";
  import { cssColor, hover, type SeriesSpec } from "./sync.svelte";
  import { glowPlugin } from "./glow";

  let { name, series, windowS, height, marks = [], range, axisValue }: {
    name: string; series: SeriesSpec[]; windowS: number; height: number; marks?: FanEvent[]; range?: [number, number];
    /** Y-axis tick text (default: the plain number). */
    axisValue?: (v: number) => string;
  } = $props();

  let el: HTMLDivElement;
  let u: uPlot | undefined;
  let built = "";

  /** One shared x array; each series aligned to it by timestamp. */
  function data(): uPlot.AlignedData {
    const since = store.now - windowS;
    const per = series.map((s) => store.series(s.id, since));
    const longest = per.reduce((a, b) => (b.t.length > a.t.length ? b : a), { t: [] as number[], v: [] as number[] });
    const xs = longest.t;
    const cols = per.map((p) => {
      const m = new Map(p.t.map((t, i) => [t, p.v[i]]));
      return xs.map((t) => m.get(t) ?? null);
    });
    return [xs, ...cols] as uPlot.AlignedData;
  }

  function build() {
    u?.destroy();
    const dpr = devicePixelRatio;
    const grid = cssColor("--grid"), dim = cssColor("--dim");
    const opts: uPlot.Options = {
      width: el.clientWidth || 600,
      height,
      legend: { show: false },
      padding: [6, 4, 0, 0],
      cursor: { sync: { key: "sf" }, points: { size: 6 }, drag: { x: false, y: false } },
      scales: {
        x: { time: false, range: () => [store.now - windowS, store.now] },
        y: range ? { range: () => range } : { range: (_u, lo, hi) => [Math.min(0, lo), hi > 0 ? hi * 1.12 : 1] },
      },
      axes: [
        { show: false },
        { side: 1, size: 44, stroke: dim, grid: { stroke: grid, width: 1 }, ticks: { show: false }, font: `${10}px system-ui`, gap: 4, values: axisValue ? (_u: uPlot, splits: number[]) => splits.map(axisValue) : undefined },
      ],
      series: [
        {},
        ...series.map((s): uPlot.Series => {
          const c = cssColor(s.color);
          return {
            label: s.label,
            stroke: c,
            width: s.dashed ? 1.5 : 2,
            dash: s.dashed ? [4 * dpr, 4 * dpr] : undefined,
            spanGaps: false,
            points: { show: false },
            // Flat tint under the line (no gradients).
            fill: s.fill ? c + "33" : undefined,
          };
        }),
      ],
      plugins: [glowPlugin()],
      hooks: {
        draw: [
          (pl) => {
            const ctx = pl.ctx, mk = cssColor("--mark");
            ctx.save();
            let lastLabel = -Infinity;
            for (const m of marks) {
              if (m.t < store.now - windowS) continue;
              const x = pl.valToPos(m.t, "x", true);
              ctx.strokeStyle = mk; ctx.globalAlpha = 0.85; ctx.lineWidth = dpr;
              ctx.setLineDash([3 * dpr, 4 * dpr]);
              ctx.beginPath(); ctx.moveTo(x, pl.bbox.top); ctx.lineTo(x, pl.bbox.top + pl.bbox.height); ctx.stroke();
              const text = m.kind === "take" ? "SiliconFan ▲" : "Apple ▼";
              ctx.font = `${10 * dpr}px system-ui`;
              if (height > 80 && x > lastLabel) {
                ctx.setLineDash([]); ctx.fillStyle = mk;
                ctx.fillText(text, x + 4 * dpr, pl.bbox.top + 11 * dpr);
                lastLabel = x + ctx.measureText(text).width + 10 * dpr;
              }
            }
            ctx.restore();
          },
        ],
        setCursor: [
          (pl) => {
            const idx = pl.cursor.idx;
            if (idx == null || pl.cursor.left == null || pl.cursor.left < 0) {
              if (pl.cursor.event) hover.t = null;
              return;
            }
            hover.t = pl.data[0][idx] ?? null;
            const r = pl.over.getBoundingClientRect();
            if (pl.cursor.event) { hover.x = r.left + (pl.cursor.left ?? 0); hover.y = r.top + (pl.cursor.top ?? 0); }
          },
        ],
      },
    };
    u = new uPlot(opts, data(), el);
    built = key();
  }

  const key = () => series.map((s) => s.id + s.color + s.dashed).join("|") + document.documentElement.className + height;

  // Scrolled out of view: no redraws until it comes back (it then catches up at once).
  let inView = $state(true);

  onMount(() => {
    build();
    const ro = new ResizeObserver(() => u?.setSize({ width: el.clientWidth, height }));
    ro.observe(el);
    const mo = new MutationObserver(() => build());
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
    const io = typeof IntersectionObserver === "undefined" ? null : new IntersectionObserver((e) => (inView = e.some((x) => x.isIntersecting)));
    io?.observe(el);
    return () => { ro.disconnect(); mo.disconnect(); io?.disconnect(); };
  });
  onDestroy(() => { u?.destroy(); delete hover.charts[name]; });

  $effect(() => {
    hover.charts[name] = series;
  });

  $effect(() => {
    void store.tick; void windowS; void marks;
    if (!u || store.paused || ui.hidden || !inView) return;
    if (key() !== built) build();
    else u.setData(data());
  });
</script>

<div class="chart" bind:this={el} onmouseleave={() => (hover.t = null)} role="img" aria-label={name}></div>

<style>
  .chart { width: 100%; }
  .chart :global(.u-over) { cursor: crosshair; }
</style>
