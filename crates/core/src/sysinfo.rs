//! What the machine is: chip, clusters, GPU, Neural Engine, memory.
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum CoreType {
    Efficiency,
    #[default]
    Performance,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct ClusterInfo {
    pub name: Option<String>,
    pub core_type: CoreType,
    pub cpus: Vec<usize>,
    pub max_mhz: f64,
    /// cpufreq governor, e.g. "schedutil"; "performance" pins the clock at max.
    pub governor: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct GpuInfo {
    pub generation: Option<String>,
    pub cores: Option<u32>,
    pub max_mhz: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct AneInfo {
    pub cores: u32,
    pub tops: f64,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct MemoryInfo {
    pub total_bytes: Option<u64>,
    pub kind: Option<String>,
    pub bus_bits: Option<u32>,
    pub peak_gbs: Option<f64>,
}

/// Fixed chip facts, owned (see `chips::ChipFacts` for the built-in table).
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Chip {
    pub name: String,
    pub codename: Option<String>,
    pub process: Option<String>,
    pub transistors_b: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Board {
    pub model: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct SystemInfo {
    pub soc: Option<String>,
    pub board: Option<String>,
    pub chip: Option<Chip>,
    pub board_facts: Option<Board>,
    pub clusters: Vec<ClusterInfo>,
    pub gpu: Option<GpuInfo>,
    pub ane: Option<AneInfo>,
    pub memory: MemoryInfo,
    pub smc: SmcStatus,
}

/// State of the optional `siliconfan_smc` module (extra SMC sensors).
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SmcStatus {
    #[default]
    NotLoaded,
    Active { keys: usize },
    Error { message: String },
}
