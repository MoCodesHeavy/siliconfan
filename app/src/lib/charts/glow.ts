import type uPlot from "uplot";

/**
 * Soft "glow" under each solid line: the same path stroked wider and faint. No canvas
 * shadowBlur — that's a per-frame blur and blows the CPU budget in WebKitGTK.
 */
export function glowPlugin(): uPlot.Plugin {
  return {
    hooks: {
      drawSeries: (u: uPlot, si: number) => {
        const s = u.series[si] as uPlot.Series & { _paths?: { stroke?: Path2D } };
        const path = s._paths?.stroke;
        if (!path || !s.show || s.dash) return;
        const ctx = u.ctx;
        ctx.save();
        ctx.beginPath();
        ctx.rect(u.bbox.left, u.bbox.top, u.bbox.width, u.bbox.height);
        ctx.clip();
        ctx.strokeStyle = String(s.stroke);
        ctx.lineJoin = "round";
        ctx.globalAlpha = 0.12;
        ctx.lineWidth = 7 * devicePixelRatio;
        ctx.stroke(path);
        ctx.globalAlpha = 0.22;
        ctx.lineWidth = 4 * devicePixelRatio;
        ctx.stroke(path);
        ctx.restore();
      },
    },
  };
}
