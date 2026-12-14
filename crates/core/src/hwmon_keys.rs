//! The SMC keys Asahi's `macsmc_hwmon` driver publishes for the M2 MacBook Pro (from the device
//! tree), so macOS can report them under the same `hwmon.macsmc_hwmon.*` IDs as Fedora.

use crate::metric::{Group, Unit};

pub struct HwmonKey {
    pub key: &'static str,
    pub label: &'static str,
    pub group: Group,
    pub unit: Unit,
}

const fn k(key: &'static str, label: &'static str, group: Group, unit: Unit) -> HwmonKey {
    HwmonKey { key, label, group, unit }
}

/// The non-fan sensors (fans: [`fan_keys`]). Labels exactly as the device tree gives them.
pub const ASAHI_KEYS: &[HwmonKey] = &[
    k("ID0R", "AC Input Current", Group::Current, Unit::Ampere),
    k("PDTR", "AC Input Power", Group::Power, Unit::Watt),
    k("PHPC", "Heatpipe Power", Group::Power, Unit::Watt),
    k("PMVR", "3.8 V Rail Power", Group::Power, Unit::Watt),
    k("PSTR", "Total System Power", Group::Power, Unit::Watt),
    k("TB0T", "Battery Hotspot", Group::Temperature, Unit::Celsius),
    k("TCHP", "Charge Regulator Temp", Group::Temperature, Unit::Celsius),
    k("TH0x", "NAND Flash Temperature", Group::Temperature, Unit::Celsius),
    k("TW0P", "WiFi/BT Module Temp", Group::Temperature, Unit::Celsius),
    k("SBAV", "Battery Voltage", Group::Voltage, Unit::Volt),
    k("VD0R", "Charger Input Voltage", Group::Voltage, Unit::Volt),
];

/// `"Heatpipe Power"` -> `"heatpipe-power"` (the Linux hwmon reader's ID rule).
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.trim().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// `"Heatpipe Power"` -> `"hwmon.macsmc_hwmon.heatpipe-power"`.
pub fn hwmon_id(label: &str) -> String {
    format!("hwmon.macsmc_hwmon.{}", slug(label))
}

/// Fan `index` (0-based): "Fan", then "Fan 2", … (a second fan is untested).
pub fn fan_label(index: usize) -> String {
    if index == 0 { "Fan".into() } else { format!("Fan {}", index + 1) }
}

/// `[actual, target, min, max, mode]` keys of fan `index`.
pub fn fan_keys(index: usize) -> [String; 5] {
    ["Ac", "Tg", "Mn", "Mx", "Md"].map(|s| format!("F{index}{s}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_match_fedora() {
        assert_eq!(hwmon_id("Heatpipe Power"), "hwmon.macsmc_hwmon.heatpipe-power");
        assert_eq!(hwmon_id("3.8 V Rail Power"), "hwmon.macsmc_hwmon.3-8-v-rail-power");
        assert_eq!(hwmon_id("WiFi/BT Module Temp"), "hwmon.macsmc_hwmon.wifi-bt-module-temp");
        assert_eq!(hwmon_id("Fan"), "hwmon.macsmc_hwmon.fan");
        assert_eq!(slug("  Heatpipe   Power "), "heatpipe-power");
    }

    #[test]
    fn table_has_eleven_unique_keys() {
        assert_eq!(ASAHI_KEYS.len(), 11);
        let keys: HashSet<_> = ASAHI_KEYS.iter().map(|k| k.key).collect();
        assert_eq!(keys.len(), 11);
        assert!(ASAHI_KEYS.iter().all(|k| k.key.len() == 4));
    }

    #[test]
    fn fan_naming() {
        assert_eq!(fan_label(0), "Fan");
        assert_eq!(fan_label(1), "Fan 2");
        assert_eq!(fan_keys(0), ["F0Ac", "F0Tg", "F0Mn", "F0Mx", "F0Md"].map(String::from));
        assert_eq!(fan_keys(1)[1], "F1Tg");
    }

    #[test]
    fn units_match_linux_hwmon() {
        let by = |k: &str| ASAHI_KEYS.iter().find(|r| r.key == k).unwrap();
        for k in ["PDTR", "PHPC", "PMVR", "PSTR"] {
            assert_eq!((by(k).group, by(k).unit), (Group::Power, Unit::Watt), "{k}");
        }
        for k in ["TB0T", "TCHP", "TH0x", "TW0P"] {
            assert_eq!((by(k).group, by(k).unit), (Group::Temperature, Unit::Celsius), "{k}");
        }
        for k in ["SBAV", "VD0R"] {
            assert_eq!((by(k).group, by(k).unit), (Group::Voltage, Unit::Volt), "{k}");
        }
        assert_eq!((by("ID0R").group, by("ID0R").unit), (Group::Current, Unit::Ampere));
        assert_eq!(by("TH0x").label, "NAND Flash Temperature");
    }
}
