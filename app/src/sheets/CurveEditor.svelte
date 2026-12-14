<script lang="ts">
  import { addPoint, movePoint, removePoint, type Pt } from "../lib/curve-edit";
  import { fmtRpm } from "../lib/format";
  import type { Unit } from "../lib/ipc";

  let { points, onchange, yRange, unit, live, apple, appleDots = [], appleMode = false, disabled = false }: {
    points: Pt[]; onchange: (p: Pt[]) => void; yRange: [number, number]; unit: Unit | undefined;
    live?: { x: number; y: number }; apple?: number; appleDots?: Pt[]; appleMode?: boolean; disabled?: boolean;
  } = $props();

  const W = 560, H = 280, L = 52, B = 30, T = 12, Rp = 12;
  const xMax = $derived.by(() => {
    const base = unit === "celsius" ? 100 : unit === "percent" ? 100 : unit === "watt" ? 30 : 0;
    return Math.max(base, ...points.map((p) => p[0] * 1.2), live ? live.x * 1.2 : 0, 1);
  });
  const xMin = $derived(unit === "celsius" ? 30 : 0);
  const sx = (x: number) => L + ((x - xMin) / (xMax - xMin)) * (W - L - Rp);
  const sy = (y: number) => H - B - ((y - yRange[0]) / (yRange[1] - yRange[0])) * (H - B - T);
  const ix = (px: number) => xMin + ((px - L) / (W - L - Rp)) * (xMax - xMin);
  const iy = (py: number) => yRange[0] + ((H - B - py) / (H - B - T)) * (yRange[1] - yRange[0]);
  const xTicks = $derived(Array.from({ length: 6 }, (_, i) => xMin + ((xMax - xMin) * i) / 5));
  const yTicks = $derived(Array.from({ length: 5 }, (_, i) => yRange[0] + ((yRange[1] - yRange[0]) * i) / 4));
  const unitText = $derived(unit === "celsius" ? "°C" : unit === "watt" ? "W" : unit === "percent" ? "%" : unit === "mhz" ? "MHz" : "");
  const line = $derived(points.length ? [[xMin, points[0][1]] as Pt, ...points, [xMax, points[points.length - 1][1]] as Pt] : []);

  let svg: SVGSVGElement;
  let drag = $state<number | null>(null);
  function pos(e: MouseEvent) {
    const r = svg.getBoundingClientRect();
    return [((e.clientX - r.left) / r.width) * W, ((e.clientY - r.top) / r.height) * H];
  }
  function move(e: PointerEvent) {
    if (drag === null || disabled) return;
    const [px, py] = pos(e);
    onchange(movePoint(points, drag, Math.round(ix(px) * 10) / 10, Math.round(iy(py) / 10) * 10, yRange));
  }
  function add(e: MouseEvent) {
    if (disabled) return;
    const [px, py] = pos(e);
    onchange(addPoint(points, Math.round(ix(px) * 10) / 10, Math.round(iy(py) / 10) * 10, yRange));
  }
</script>

<svg bind:this={svg} viewBox="0 0 {W} {H}" class="ed" class:disabled onpointermove={move} onpointerup={() => (drag = null)} onpointerleave={() => (drag = null)} ondblclick={add} role="application" aria-label="Curve editor">
  {#each xTicks as x (x)}
    <line x1={sx(x)} x2={sx(x)} y1={T} y2={H - B} class="g" />
    <text x={sx(x)} y={H - B + 16} text-anchor="middle">{Math.round(x)}{unitText ? ` ${unitText}` : ""}</text>
  {/each}
  {#each yTicks as y (y)}
    <line x1={L} x2={W - Rp} y1={sy(y)} y2={sy(y)} class="g" />
    <text x={L - 6} y={sy(y) + 4} text-anchor="end">{fmtRpm(y)}</text>
  {/each}
  {#if apple !== undefined}
    <line x1={L} x2={W - Rp} y1={sy(Math.max(apple, yRange[0]))} y2={sy(Math.max(apple, yRange[0]))} class="apple" />
    <text x={W - Rp} y={sy(Math.max(apple, yRange[0])) - 5} text-anchor="end" class="apple-t">Apple now {fmtRpm(apple)}</text>
  {/if}
  {#if appleMode && appleDots.length > 1}
    <polyline points={appleDots.filter((p) => p[0] >= xMin && p[0] <= xMax).map((p) => `${sx(p[0])},${sy(Math.max(yRange[0], Math.min(p[1], yRange[1])))}`).join(" ")} class="apple-line" />
  {/if}
  {#if appleMode && !appleDots.length}
    <text x={(L + W - Rp) / 2} y={(T + H - B) / 2} text-anchor="middle" class="collect">Collecting Apple's curve — stay in Auto for a few minutes</text>
  {/if}
  {#each appleDots.filter((p) => p[0] >= xMin && p[0] <= xMax) as p (p[0])}
    <circle cx={sx(p[0])} cy={sy(Math.max(yRange[0], Math.min(p[1], yRange[1])))} r={appleMode ? 4 : 3} class="apple-dot" class:strong={appleMode}><title>Apple: {p[0]} {unitText} → {fmtRpm(p[1])} rpm</title></circle>
  {/each}
  {#if line.length}
    <g class:ghost={appleMode}>
    <polygon points="{sx(xMin)},{H - B} {line.map((p) => `${sx(p[0])},${sy(p[1])}`).join(' ')} {sx(xMax)},{H - B}" class="fill" />
    <polyline points={line.map((p) => `${sx(p[0])},${sy(p[1])}`).join(" ")} class="curve" />
    </g>
  {/if}
  {#each appleMode ? [] : points as p, i (i)}
    <circle cx={sx(p[0])} cy={sy(p[1])} r="7" class="pt" class:active={drag === i} role="button" tabindex="-1" aria-label="Curve point {i + 1}"
      onpointerdown={(e) => { if (!disabled) { drag = i; (e.target as Element).setPointerCapture(e.pointerId); } }}
      oncontextmenu={(e) => { e.preventDefault(); if (!disabled) onchange(removePoint(points, i)); }}>
      <title>{p[0]} {unitText} → {fmtRpm(p[1])} rpm</title>
    </circle>
  {/each}
  {#if live}
    <circle cx={sx(Math.min(live.x, xMax))} cy={sy(Math.max(yRange[0], Math.min(live.y, yRange[1])))} r="6" class="live" />
    <text x={sx(Math.min(live.x, xMax)) + 10} y={sy(Math.max(yRange[0], Math.min(live.y, yRange[1]))) - 10} class="live-t">now {live.x.toFixed(1)} {unitText} → {fmtRpm(live.y)} rpm</text>
  {/if}
</svg>
<p class="hint dim">{#if appleMode}Apple's curve (read-only){:else}Drag points · double-click to add · right-click to remove{#if appleDots.length}{" · "}<span class="apple-key">●</span> what Apple did (read-only, last hour){/if}{/if}</p>

<style>
  .apple-dot { fill: var(--dim); opacity: 0.7; }
  .apple-dot.strong { fill: var(--text); opacity: 0.95; }
  .apple-line { fill: none; stroke: var(--text); stroke-width: 2; opacity: 0.8; stroke-linejoin: round; }
  .ghost { opacity: 0.25; }
  .collect { font-size: 13px; }
  .apple-key { color: var(--dim); }
  .ed { width: 100%; height: auto; touch-action: none; }
  .ed.disabled { opacity: 0.7; }
  text { fill: var(--dim); font-size: 11px; }
  .g { stroke: var(--grid); }
  .apple { stroke: var(--dim); stroke-dasharray: 5 5; }
  .apple-t { fill: var(--dim); }
  .fill { fill: var(--fan); opacity: 0.12; }
  .curve { fill: none; stroke: var(--fan); stroke-width: 2.5; stroke-linejoin: round; }
  .pt { fill: var(--panel); stroke: var(--fan); stroke-width: 2.5; cursor: grab; }
  .pt.active { cursor: grabbing; fill: var(--fan); }
  .live { fill: var(--pwr); }
  .live-t { fill: var(--pwr); font-size: 12px; }
  .hint { font-size: 11px; margin: 2px 0 0; }
</style>
