use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Temperature,
    Power,
    Current,
    Voltage,
    Clock,
    Load,
    Memory,
    Fan,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Celsius,
    Watt,
    Ampere,
    Volt,
    #[serde(rename = "mhz")]
    MHz,
    Percent,
    Bytes,
    Rpm,
    /// A plain number of things (e.g. Neural Engine jobs).
    Count,
    /// Memory traffic, bytes per second (e.g. the Neural Engine's on macOS).
    BytesPerSecond,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct MetricInfo {
    pub id: String,
    pub label: String,
    pub group: Group,
    pub unit: Unit,
    /// What this reading *is* (e.g. `power.system`), shared across OSes; see `roles`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
}

impl MetricInfo {
    pub fn new(id: impl Into<String>, label: impl Into<String>, group: Group, unit: Unit) -> MetricInfo {
        MetricInfo { id: id.into(), label: label.into(), group, unit, role: None }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Sample {
    pub id: String,
    pub value: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_omitted_when_none() {
        let j = serde_json::to_string(&MetricInfo::new("a", "A", Group::Power, Unit::Watt)).unwrap();
        assert!(!j.contains("role"), "{j}");
    }

    #[test]
    fn old_json_without_role_parses() {
        let m: MetricInfo = serde_json::from_str(r#"{"id":"a","label":"A","group":"power","unit":"watt"}"#).unwrap();
        assert_eq!(m.role, None);
    }

    #[test]
    fn unit_serializes_lowercase() {
        assert_eq!(serde_json::to_string(&Unit::MHz).unwrap(), "\"mhz\"");
        assert_eq!(serde_json::to_string(&Group::Temperature).unwrap(), "\"temperature\"");
    }
}
