//! The `siliconfan_smc` text protocol and SMC value decoding.
//!
//! `list` → `#count N` then `KEY TYPE SIZE` per readable, non-function key (spaces in TYPE
//! sent as `_`). `read K…` → `KEY hexbytes` or `KEY !Eerr`.
use std::collections::{HashMap, HashSet};

use crate::metric::{Group, Unit};

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ListedKey {
    pub key: String,
    /// FourCC type with spaces restored, e.g. "flt ".
    pub ty: String,
    pub size: u8,
}

fn valid_key(k: &str) -> bool {
    k.len() == 4 && k.bytes().all(|b| b.is_ascii_graphic())
}

/// Ignores `#` lines and malformed lines.
pub fn parse_list(text: &str) -> Vec<ListedKey> {
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let (key, ty, size) = (it.next()?, it.next()?, it.next()?.parse().ok()?);
            (valid_key(key) && ty.len() == 4 && it.next().is_none())
                .then(|| ListedKey { key: key.into(), ty: ty.replace('_', " "), size })
        })
        .collect()
}

/// `KEY hexbytes` lines; error (`!…`) and malformed lines are left out.
pub fn parse_read(text: &str) -> HashMap<String, Vec<u8>> {
    text.lines()
        .filter_map(|l| {
            let (key, hex) = l.split_once(' ')?;
            if !valid_key(key) || hex.starts_with('!') || hex.len() % 2 != 0 || hex.is_empty() {
                return None;
            }
            let bytes = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok()).collect::<Option<Vec<u8>>>()?;
            Some((key.to_string(), bytes))
        })
        .collect()
}

/// Little-endian SMC values: flt (f32), ioft (48.16 fixed u64), ui8–64, si8–64, flag.
/// Any other type, a size that doesn't match, or a non-finite result → None.
pub fn decode(ty: &str, b: &[u8]) -> Option<f64> {
    fn arr<const N: usize>(b: &[u8]) -> Option<[u8; N]> {
        b.try_into().ok()
    }
    let v = match ty {
        "flt " => f32::from_le_bytes(arr(b)?) as f64,
        "ioft" => u64::from_le_bytes(arr(b)?) as f64 / 65536.0,
        "ui8 " => u8::from_le_bytes(arr(b)?) as f64,
        "ui16" => u16::from_le_bytes(arr(b)?) as f64,
        "ui32" => u32::from_le_bytes(arr(b)?) as f64,
        "ui64" => u64::from_le_bytes(arr(b)?) as f64,
        "si8 " => i8::from_le_bytes(arr(b)?) as f64,
        "si16" => i16::from_le_bytes(arr(b)?) as f64,
        "si32" => i32::from_le_bytes(arr(b)?) as f64,
        "si64" => i64::from_le_bytes(arr(b)?) as f64,
        "flag" => match arr::<1>(b)? { [0] => 0.0, [1] => 1.0, _ => return None },
        _ => return None,
    };
    v.is_finite().then_some(v)
}

/// Sensor group/unit from the key's first letter; other letters aren't sensors.
pub fn sensor_kind(key: &str) -> Option<(Group, Unit)> {
    match key.as_bytes().first()? {
        b'T' => Some((Group::Temperature, Unit::Celsius)),
        b'P' => Some((Group::Power, Unit::Watt)),
        b'I' => Some((Group::Current, Unit::Ampere)),
        b'V' => Some((Group::Voltage, Unit::Volt)),
        _ => None,
    }
}

const NUMERIC: [&str; 10] = ["flt ", "ioft", "ui8 ", "ui16", "ui32", "ui64", "si8 ", "si16", "si32", "si64"];

/// Sensor-shaped keys with a numeric type, minus `skip` (keys macsmc_hwmon already exposes).
pub fn select(listed: &[ListedKey], skip: &HashSet<String>) -> Vec<ListedKey> {
    listed
        .iter()
        .filter(|k| sensor_kind(&k.key).is_some() && NUMERIC.contains(&k.ty.as_str()) && !skip.contains(&k.key))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lk(key: &str, ty: &str) -> ListedKey {
        ListedKey { key: key.into(), ty: ty.into(), size: 4 }
    }

    #[test]
    fn parse_list_reads_keys_and_skips_count() {
        let v = parse_list("#count 1234\nTp01 flt_ 4\nbad\nPSTR flt_ 4\n");
        assert_eq!(v, vec![lk("Tp01", "flt "), lk("PSTR", "flt ")]);
    }

    #[test]
    fn parse_read_maps_hex_and_drops_errors() {
        let m = parse_read("Tp01 0000c842\nZZZZ !EPERM\nbad\n");
        assert_eq!(m.len(), 1);
        assert_eq!(m["Tp01"], vec![0, 0, 0xc8, 0x42]);
    }

    #[test]
    fn decode_flt_and_ioft() {
        assert_eq!(decode("flt ", &100f32.to_le_bytes()), Some(100.0));
        assert_eq!(decode("ioft", &(3u64 << 16).to_le_bytes()), Some(3.0));
        assert_eq!(decode("ui16", &500u16.to_le_bytes()), Some(500.0));
        assert_eq!(decode("si8 ", &(-5i8).to_le_bytes()), Some(-5.0));
        assert_eq!(decode("flag", &[1]), Some(1.0));
    }

    #[test]
    fn unknown_types_and_bad_sizes_decode_to_none() {
        assert_eq!(decode("hex_", &[1, 2, 3, 4]), None);
        assert_eq!(decode("ch8*", b"abcd"), None);
        assert_eq!(decode("sp78", &[0, 1]), None);
        assert_eq!(decode("flt ", &[0, 1]), None);
        assert_eq!(decode("flt ", &f32::NAN.to_le_bytes()), None);
    }

    #[test]
    fn list_keeps_only_sensor_shaped_numeric() {
        let listed = vec![lk("Tp01", "flt "), lk("PSTR", "flt "), lk("F0Ac", "flt "), lk("TB0T", "flt "), lk("Tz00", "hex_"), lk("#KEY", "ui32")];
        let skip: HashSet<String> = ["TB0T".to_string()].into();
        let keys: Vec<String> = select(&listed, &skip).into_iter().map(|k| k.key).collect();
        assert_eq!(keys, vec!["Tp01", "PSTR"]);
    }

    #[test]
    fn sensor_kinds() {
        assert_eq!(sensor_kind("Tp01"), Some((Group::Temperature, Unit::Celsius)));
        assert_eq!(sensor_kind("PSTR"), Some((Group::Power, Unit::Watt)));
        assert_eq!(sensor_kind("ID0R"), Some((Group::Current, Unit::Ampere)));
        assert_eq!(sensor_kind("VD0R"), Some((Group::Voltage, Unit::Volt)));
        assert_eq!(sensor_kind("F0Ac"), None);
    }
}
