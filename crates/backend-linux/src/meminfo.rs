use std::collections::HashMap;

use siliconfan_core::metric::{Group, MetricInfo, Sample, Unit};

/// Memory metrics in bytes from `/proc/meminfo` text.
pub fn parse_meminfo(s: &str) -> Vec<Sample> {
    let kv: HashMap<&str, f64> = s
        .lines()
        .filter_map(|l| {
            let (k, rest) = l.split_once(':')?;
            Some((k.trim(), rest.split_whitespace().next()?.parse::<f64>().ok()? * 1024.0))
        })
        .collect();
    let mut out = Vec::new();
    let mut push = |id: &str, v: Option<f64>| {
        if let Some(value) = v {
            out.push(Sample { id: id.into(), value });
        }
    };
    let (total, avail) = (kv.get("MemTotal").copied(), kv.get("MemAvailable").copied());
    push("mem.total", total);
    push("mem.available", avail);
    push("mem.used", total.zip(avail).map(|(t, a)| t - a));
    push("swap.used", kv.get("SwapTotal").zip(kv.get("SwapFree")).map(|(t, f)| t - f));
    out
}

pub fn mem_infos() -> Vec<MetricInfo> {
    [("mem.total", "Memory total"), ("mem.available", "Memory available"), ("mem.used", "Memory used"), ("swap.used", "Swap used")]
        .into_iter()
        .map(|(id, label)| MetricInfo::new(id, label, Group::Memory, Unit::Bytes))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meminfo_used_is_total_minus_available() {
        let s = "MemTotal:        7654321 kB\nMemFree:  100 kB\nMemAvailable:    1000000 kB\nSwapTotal: 2000 kB\nSwapFree: 500 kB\n";
        let v = parse_meminfo(s);
        let g = |id: &str| v.iter().find(|x| x.id == id).map(|x| x.value);
        assert_eq!(g("mem.total"), Some(7654321. * 1024.));
        assert_eq!(g("mem.available"), Some(1000000. * 1024.));
        assert_eq!(g("mem.used"), Some(6654321. * 1024.));
        assert_eq!(g("swap.used"), Some(1500. * 1024.));
    }

    #[test]
    fn garbage_meminfo_gives_nothing() {
        assert!(parse_meminfo("nonsense").is_empty());
    }
}
