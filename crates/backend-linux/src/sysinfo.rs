//! Chip, board, clusters, GPU and memory from the device tree, cpufreq and meminfo.
use std::fs;
use std::path::Path;

use siliconfan_core::chips::{board_facts, chip_facts};
use siliconfan_core::sysinfo::{AneInfo, Board, Chip, ClusterInfo, GpuInfo, MemoryInfo, SystemInfo};

use crate::topology;

/// NUL-separated device-tree string list.
fn strings(p: &Path) -> Vec<String> {
    fs::read(p)
        .map(|b| b.split(|c| *c == 0).filter(|s| !s.is_empty()).map(|s| String::from_utf8_lossy(s).into_owned()).collect())
        .unwrap_or_default()
}

fn gpu(dt: &Path) -> Option<GpuInfo> {
    let node = fs::read_dir(dt.join("soc")).ok()?.filter_map(|e| e.ok()).find(|e| e.file_name().to_string_lossy().starts_with("gpu@"))?;
    let generation = strings(&node.path().join("compatible"))
        .iter()
        .filter_map(|c| c.strip_prefix("apple,agx-"))
        .find(|g| g.starts_with('g'))
        .map(|g| g.to_ascii_uppercase());
    let max_hz = fs::read_dir(dt.join("opp-table-gpu"))
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| fs::read(e.ok()?.path().join("opp-hz")).ok())
        .filter_map(|b| <[u8; 8]>::try_from(b.as_slice()).ok().map(u64::from_be_bytes))
        .max();
    Some(GpuInfo { generation, cores: None, max_mhz: max_hz.map(|hz| hz as f64 / 1e6) })
}

/// Reads what it can; anything missing stays `None`. `dt` is normally `/proc/device-tree`.
pub fn read_system_info(dt: &Path, sys_cpu: &Path, meminfo: &str) -> SystemInfo {
    let compat = strings(&dt.join("compatible"));
    let apple: Vec<&str> = compat.iter().filter_map(|c| c.strip_prefix("apple,")).filter(|c| *c != "arm-platform").collect();
    let soc = apple.iter().find(|c| c.starts_with('t') && c[1..].chars().all(|d| d.is_ascii_digit())).map(|s| s.to_string());
    let board = apple.iter().find(|c| Some(**c) != soc.as_deref()).map(|s| s.to_string());
    let facts = soc.as_deref().and_then(chip_facts);
    let bfacts = board.as_deref().and_then(board_facts);
    let mut gpu = gpu(dt);
    if let (Some(g), Some(b)) = (gpu.as_mut(), bfacts) {
        g.cores = b.gpu_cores;
    }
    let total_kb = meminfo
        .lines()
        .find_map(|l| l.strip_prefix("MemTotal:"))
        .and_then(|r| r.split_whitespace().next()?.parse::<u64>().ok());
    SystemInfo {
        chip: facts.map(|f| Chip {
            name: f.name.into(),
            codename: f.codename.map(Into::into),
            process: f.process.map(Into::into),
            transistors_b: f.transistors_b,
        }),
        board_facts: bfacts.map(|b| Board { model: b.model.into() }),
        clusters: topology::clusters(sys_cpu)
            .into_iter()
            .map(|c| ClusterInfo { name: c.name, core_type: c.core_type, cpus: c.cpus, max_mhz: c.max_mhz, governor: c.governor })
            .collect(),
        gpu,
        ane: facts.and_then(|f| Some(AneInfo { cores: f.ane_cores?, tops: f.ane_tops? })),
        memory: MemoryInfo {
            total_bytes: total_kb.map(|k| k * 1024),
            kind: facts.and_then(|f| f.mem_kind).map(Into::into),
            bus_bits: facts.and_then(|f| f.mem_bus_bits),
            peak_gbs: facts.and_then(|f| f.mem_peak_gbs),
        },
        soc,
        board,
        smc: Default::default(), // filled by LinuxBackend
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn dt_fixture(dt: &Path) {
        fs::create_dir_all(dt.join("soc/gpu@206400000")).unwrap();
        fs::write(dt.join("compatible"), b"apple,j493\0apple,t8112\0apple,arm-platform\0").unwrap();
        fs::write(dt.join("soc/gpu@206400000/compatible"), b"apple,agx-t8112\0apple,agx-g14g\0").unwrap();
        for (n, hz) in [("opp00", 444_000_000u64), ("opp08", 1_398_000_000)] {
            let d = dt.join("opp-table-gpu").join(n);
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("opp-hz"), hz.to_be_bytes()).unwrap();
        }
    }

    #[test]
    fn j493_fixture() {
        let t = tempfile::tempdir().unwrap();
        let dt = t.path().join("dt");
        dt_fixture(&dt);
        let cpu = t.path().join("cpu");
        crate::topology::tests::j493(&cpu);
        let i = read_system_info(&dt, &cpu, "MemTotal:        7654321 kB\n");
        assert_eq!((i.soc.as_deref(), i.board.as_deref()), (Some("t8112"), Some("j493")));
        assert_eq!(i.chip.as_ref().map(|c| c.name.as_str()), Some("Apple M2"));
        assert_eq!(i.board_facts.as_ref().map(|b| b.model.as_str()), Some("MacBook Pro (13-inch, M2, 2022)"));
        let g = i.gpu.unwrap();
        assert_eq!((g.generation.as_deref(), g.cores, g.max_mhz), (Some("G14G"), Some(10), Some(1398.0)));
        let a = i.ane.unwrap();
        assert_eq!((a.cores, a.tops), (16, 15.8));
        assert_eq!(i.memory.total_bytes, Some(7654321 * 1024));
        assert_eq!(i.memory.kind.as_deref(), Some("LPDDR5-6400"));
        assert_eq!(i.clusters.len(), 2);
        assert_eq!(i.clusters[1].name.as_deref(), Some("Avalanche"));
        assert_eq!(i.clusters[1].governor.as_deref(), Some("performance"));
    }

    #[test]
    fn missing_dt_is_empty() {
        let t = tempfile::tempdir().unwrap();
        let i = read_system_info(&t.path().join("nope"), &t.path().join("nope2"), "");
        assert_eq!((i.soc, i.gpu, i.ane), (None, None, None));
        assert!(i.clusters.is_empty());
    }
}
