//! Built-in facts about Apple silicon that can't be read live.
use crate::sysinfo::CoreType;

/// Core microarchitecture name from MIDR implementer/part.
/// Parts as named in the Linux kernel's `arch/arm64/include/asm/cputype.h` (`APPLE_M1_*`,
/// `APPLE_M2_*`). M3/M4 are added only once they appear there or in the Asahi docs.
pub fn core_name(implementer: u32, part: u32) -> Option<(&'static str, CoreType)> {
    use CoreType::{Efficiency as E, Performance as P};
    if implementer != 0x61 {
        return None;
    }
    Some(match part {
        0x022 | 0x024 | 0x028 => ("Icestorm", E),
        0x023 | 0x025 | 0x029 => ("Firestorm", P),
        0x032 | 0x034 | 0x038 => ("Blizzard", E),
        0x033 | 0x035 | 0x039 => ("Avalanche", P),
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ChipFacts {
    pub name: &'static str,
    pub codename: Option<&'static str>,
    pub process: Option<&'static str>,
    pub transistors_b: Option<f64>,
    pub ane_cores: Option<u32>,
    pub ane_tops: Option<f64>,
    pub mem_kind: Option<&'static str>,
    pub mem_bus_bits: Option<u32>,
    pub mem_peak_gbs: Option<f64>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BoardFacts {
    pub model: &'static str,
    pub gpu_cores: Option<u32>,
}

#[allow(clippy::too_many_arguments)]
const fn chip(
    name: &'static str,
    codename: Option<&'static str>,
    process: Option<&'static str>,
    transistors_b: f64,
    ane: (u32, f64),
    mem_kind: &'static str,
    mem_bus_bits: u32,
    mem_peak_gbs: f64,
) -> ChipFacts {
    ChipFacts {
        name,
        codename,
        process,
        transistors_b: Some(transistors_b),
        ane_cores: Some(ane.0),
        ane_tops: Some(ane.1),
        mem_kind: Some(mem_kind),
        mem_bus_bits: Some(mem_bus_bits),
        mem_peak_gbs: Some(mem_peak_gbs),
    }
}

/// Facts by SoC id (`tXXXX`, from the device tree / Asahi docs).
/// Names, transistor counts, Neural Engine and memory figures: Apple's newsroom
/// announcements for each chip (apple.com/newsroom, 2020-11 M1, 2021-10 M1 Pro/Max,
/// 2022-03 M1 Ultra, 2022-06 M2, 2023-01 M2 Pro/Max, 2023-06 M2 Ultra, 2023-10 M3,
/// 2024-05 M4). SoC ids and codenames: Asahi Linux device docs (asahilinux.org/docs).
/// Anything without a source stays `None`; M3/M4 Pro/Max/Ultra are omitted until their
/// SoC ids are confirmed.
pub fn chip_facts(soc: &str) -> Option<ChipFacts> {
    const N5: Option<&str> = Some("TSMC N5");
    const N5P: Option<&str> = Some("TSMC N5P");
    Some(match soc {
        "t8103" => chip("Apple M1", Some("Tonga"), N5, 16.0, (16, 11.0), "LPDDR4X-4266", 128, 68.25),
        "t6000" => chip("Apple M1 Pro", Some("Jade Chop"), N5, 33.7, (16, 11.0), "LPDDR5-6400", 256, 200.0),
        "t6001" => chip("Apple M1 Max", Some("Jade"), N5, 57.0, (16, 11.0), "LPDDR5-6400", 512, 400.0),
        "t6002" => chip("Apple M1 Ultra", Some("Jade 2C"), N5, 114.0, (32, 22.0), "LPDDR5-6400", 1024, 800.0),
        "t8112" => chip("Apple M2", Some("Staten"), N5P, 20.0, (16, 15.8), "LPDDR5-6400", 128, 100.0),
        "t6020" => chip("Apple M2 Pro", Some("Rhodes Chop"), N5P, 40.0, (16, 15.8), "LPDDR5-6400", 256, 200.0),
        "t6021" => chip("Apple M2 Max", Some("Rhodes"), N5P, 67.0, (16, 15.8), "LPDDR5-6400", 512, 400.0),
        "t6022" => chip("Apple M2 Ultra", Some("Rhodes 2C"), N5P, 134.0, (32, 31.6), "LPDDR5-6400", 1024, 800.0),
        "t8122" => chip("Apple M3", None, None, 25.0, (16, 18.0), "LPDDR5-6400", 128, 100.0),
        "t8132" => chip("Apple M4", None, None, 28.0, (16, 38.0), "LPDDR5X-7500", 128, 120.0),
        _ => return None,
    })
}

/// Facts that depend on the machine, not the chip (e.g. how many GPU cores were enabled).
pub fn board_facts(board: &str) -> Option<BoardFacts> {
    Some(match board {
        "j493" => BoardFacts { model: "MacBook Pro (13-inch, M2, 2022)", gpu_cores: Some(10) },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m2_facts() {
        let f = chip_facts("t8112").unwrap();
        assert_eq!(f.name, "Apple M2");
        assert_eq!(f.codename, Some("Staten"));
        assert_eq!(f.process, Some("TSMC N5P"));
        assert_eq!(f.transistors_b, Some(20.0));
        assert_eq!((f.ane_cores, f.ane_tops), (Some(16), Some(15.8)));
        assert_eq!((f.mem_kind, f.mem_bus_bits, f.mem_peak_gbs), (Some("LPDDR5-6400"), Some(128), Some(100.0)));
        let b = board_facts("j493").unwrap();
        assert_eq!((b.model, b.gpu_cores), ("MacBook Pro (13-inch, M2, 2022)", Some(10)));
    }

    #[test]
    fn unknown_soc_has_no_facts() {
        assert_eq!(chip_facts("t9999"), None);
        assert_eq!(board_facts("j999"), None);
    }

    #[test]
    fn m2_parts() {
        assert_eq!(core_name(0x61, 0x032), Some(("Blizzard", CoreType::Efficiency)));
        assert_eq!(core_name(0x61, 0x033), Some(("Avalanche", CoreType::Performance)));
        assert_eq!(core_name(0x61, 0x999), None);
        assert_eq!(core_name(0x41, 0x033), None);
    }
}
