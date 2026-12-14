import type { Unit } from "./ipc";

const SEP = " ";
const group = (n: number) => Math.round(n).toString().replace(/\B(?=(\d{3})+(?!\d))/g, SEP);

/** Number only, no unit (for big readouts). */
export function fmtValue(v: number | undefined, unit: Unit): string {
  if (v === undefined || !Number.isFinite(v)) return "—";
  switch (unit) {
    case "mhz": return v >= 1000 ? (v / 1000).toFixed(2) : Math.round(v).toString();
    case "rpm": case "count": return group(v);
    case "bytes": return (v / 1e9).toFixed(1);
    case "bytes_per_second": return v >= 1e9 ? (v / 1e9).toFixed(1) : Math.round(v / 1e6).toString();
    case "percent": return Math.round(v).toString();
    case "ampere": return v.toFixed(2);
    default: return v.toFixed(1);
  }
}

export function unitLabel(v: number | undefined, unit: Unit): string {
  switch (unit) {
    case "mhz": return v !== undefined && v >= 1000 ? "GHz" : "MHz";
    case "rpm": return "rpm";
    case "bytes": return "GB";
    case "percent": return "%";
    case "ampere": return "A";
    case "volt": return "V";
    case "watt": return "W";
    case "celsius": return "°C";
    case "count": return "";
    case "bytes_per_second": return v !== undefined && v >= 1e9 ? "GB/s" : "MB/s";
  }
}

export function fmtNum(v: number | undefined, unit: Unit): string {
  const s = fmtValue(v, unit);
  const u = unitLabel(v, unit);
  return s === "—" || !u ? s : `${s} ${u}`;
}

export const fmtRpm = (v: number) => group(v);
