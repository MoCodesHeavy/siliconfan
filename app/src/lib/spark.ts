/** SVG polyline points for a small sparkline: min at the bottom, max at the top, 2 px padding. */
export function sparkPoints(v: number[], w: number, h: number): string {
  const n = v.length;
  if (n < 2) return "";
  const lo = Math.min(...v), hi = Math.max(...v), span = hi - lo || 1;
  return v.map((x, i) => `${(i / (n - 1)) * w},${h - 2 - ((x - lo) / span) * (h - 4)}`).join(" ");
}
