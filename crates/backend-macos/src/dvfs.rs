//! Clocks and GPU load from IOReport state residencies and the `pmgr` DVFS tables.
//!
//! Measured on the j493 (M2, macOS 27.3, 2026-12-05):
//! - "CPU Stats" / "CPU Complex Performance States", channels `ECPU` and `PCPU`: states `IDLE`
//!   then `V0P6`…`V6P0` (E, 7 states) or `V0P16`…`V16P0` (P, 17 states), lowest clock first,
//!   in 24 MHz ticks. They match `pmgr`'s `voltage-states1-sram` (E, 600–2424 MHz) and
//!   `voltage-states5-sram` (P, 660–3504 MHz) entry by entry.
//! - "GPU Stats" / "GPU Performance States", channel `GPUPH`: states `OFF`, `P1`…`P15`.
//!   `voltage-states9` has 9 entries, 0 (off) then 444–1398 MHz, so `Pn` is entry `n`.

/// Per-SoC `pmgr` table names: (E cluster, P cluster, GPU). Same names on M1 and M2 (as used
/// by asitop/macmon); other SoCs untested.
pub const TABLE_E: &str = "voltage-states1-sram";
pub const TABLE_P: &str = "voltage-states5-sram";
pub const TABLE_GPU: &str = "voltage-states9";

/// One IOReport state and its residency in ticks since the previous sample.
#[derive(Clone, PartialEq, Debug)]
pub struct State {
    pub name: String,
    pub ticks: i64,
}

/// A `pmgr` `voltage-states*` property (pairs of little-endian u32: Hz, mV) → MHz per entry.
pub fn table_mhz(bytes: &[u8]) -> Vec<f64> {
    bytes.as_chunks::<8>().0.iter().map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f64 / 1e6).collect()
}

/// Is this the idle/off state (not a clock)?
fn is_rest(name: &str) -> bool {
    matches!(name, "IDLE" | "OFF" | "DOWN")
}

/// Residency-weighted CPU cluster clock: the active states in order map to `table` entries in
/// order. A fully idle cluster reads as its lowest clock (it sits there between bursts). `None`
/// with no table or no ticks at all.
pub fn cluster_mhz(states: &[State], table: &[f64]) -> Option<f64> {
    if table.is_empty() || states.iter().all(|s| s.ticks <= 0) {
        return None;
    }
    let active: Vec<&State> = states.iter().filter(|s| !is_rest(&s.name)).collect();
    let mut sum = 0.0;
    let mut ticks = 0i64;
    for (s, mhz) in active.iter().zip(table) {
        sum += s.ticks.max(0) as f64 * mhz;
        ticks += s.ticks.max(0);
    }
    Some(if ticks > 0 { sum / ticks as f64 } else { table[0] })
}

/// GPU clock (residency-weighted over the powered states, 0 when the GPU was off the whole
/// time) and busy percent (share of time not `OFF`). State `Pn` is `table[n]`.
pub fn gpu(states: &[State], table: &[f64]) -> (Option<f64>, Option<f64>) {
    let total: i64 = states.iter().map(|s| s.ticks.max(0)).sum();
    if total == 0 {
        return (None, None);
    }
    let mut sum = 0.0;
    let mut active = 0i64;
    for s in states.iter().filter(|s| !is_rest(&s.name)) {
        let t = s.ticks.max(0);
        active += t;
        if let Some(mhz) = s.name.strip_prefix('P').and_then(|n| n.parse::<usize>().ok()).and_then(|n| table.get(n)) {
            sum += t as f64 * mhz;
        }
    }
    let mhz = if active > 0 && !table.is_empty() { Some(sum / active as f64) } else if table.is_empty() { None } else { Some(0.0) };
    (mhz, Some(active as f64 * 100.0 / total as f64))
}

/// Highest clock in a table.
pub fn max_mhz(table: &[f64]) -> Option<f64> {
    table.iter().copied().fold(None, |m, v| Some(m.map_or(v, |m: f64| m.max(v))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(v: &[(&str, i64)]) -> Vec<State> {
        v.iter().map(|(n, t)| State { name: n.to_string(), ticks: *t }).collect()
    }

    fn bytes(entries: &[(u32, u32)]) -> Vec<u8> {
        entries.iter().flat_map(|(hz, mv)| hz.to_le_bytes().into_iter().chain(mv.to_le_bytes())).collect()
    }

    #[test]
    fn table_from_pmgr_bytes() {
        // The j493's voltage-states1-sram (E cluster), as read from IODeviceTree:/arm-io/pmgr.
        let b = bytes(&[(600_000_000, 790), (912_000_000, 790), (1_284_000_000, 790), (1_752_000_000, 820), (2_004_000_000, 890), (2_256_000_000, 960), (2_424_000_000, 1030)]);
        let t = table_mhz(&b);
        assert_eq!(t, vec![600.0, 912.0, 1284.0, 1752.0, 2004.0, 2256.0, 2424.0]);
        assert_eq!(max_mhz(&t), Some(2424.0));
        assert_eq!(max_mhz(&[]), None);
    }

    #[test]
    fn cluster_clock_weighted_over_active_states() {
        let t = [600.0, 912.0, 1284.0];
        let s = st(&[("IDLE", 1000), ("V0P2", 0), ("V1P1", 100), ("V2P0", 300)]);
        assert_eq!(cluster_mhz(&s, &t), Some((912.0 * 100.0 + 1284.0 * 300.0) / 400.0));
    }

    #[test]
    fn idle_cluster_reads_lowest_clock() {
        let s = st(&[("IDLE", 24_000_000), ("V0P1", 0), ("V1P0", 0)]);
        assert_eq!(cluster_mhz(&s, &[600.0, 912.0]), Some(600.0));
        assert_eq!(cluster_mhz(&st(&[("IDLE", 0)]), &[600.0]), None, "no ticks: no reading");
        assert_eq!(cluster_mhz(&s, &[]), None, "no table: no reading");
    }

    #[test]
    fn gpu_states_by_number() {
        let t = [0.0, 444.0, 612.0, 808.0];
        let s = st(&[("OFF", 600), ("P1", 300), ("P2", 0), ("P3", 100), ("P15", 0)]);
        let (mhz, busy) = gpu(&s, &t);
        assert_eq!(mhz, Some((444.0 * 300.0 + 808.0 * 100.0) / 400.0));
        assert_eq!(busy, Some(40.0));
    }

    #[test]
    fn gpu_off_reads_zero() {
        let (mhz, busy) = gpu(&st(&[("OFF", 1000), ("P1", 0)]), &[0.0, 444.0]);
        assert_eq!((mhz, busy), (Some(0.0), Some(0.0)));
        assert_eq!(gpu(&st(&[("OFF", 0)]), &[0.0]), (None, None));
    }
}
