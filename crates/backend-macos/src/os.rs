//! Every OS call the backend makes, as traits. The real implementations are `os_stub.rs`
//! (macOS only, written by the Mac session); tests use `fake.rs`.
use std::io;

use siliconfan_core::sysinfo::CoreType;

/// SMC key info (AppleSMC command 9).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct KeyInfo {
    pub size: u8,
    /// FourCC type, e.g. `*b"flt "`.
    pub ty: [u8; 4],
    /// Attribute bits; [`ATTR_FUNCTION`] marks a function key (never read as a value).
    pub attr: u8,
}

/// Function-key attribute bit (as in the open-source AppleSMC tools; the Mac session confirms).
pub const ATTR_FUNCTION: u8 = 0x10;
/// Readable-key attribute bit (same source).
pub const ATTR_READ: u8 = 0x80;

/// Raw AppleSMC access over IOKit (`IOConnectCallStructMethod`, selector 2).
pub trait SmcIo: Send {
    /// Number of keys (`#KEY`).
    fn key_count(&mut self) -> io::Result<u32>;
    /// The key at `index` (command 8).
    fn key_at(&mut self, index: u32) -> io::Result<[u8; 4]>;
    /// Type, size and attributes (command 9). An error means the key doesn't exist.
    fn key_info(&mut self, key: [u8; 4]) -> io::Result<KeyInfo>;
    /// Raw value bytes (command 5).
    fn read_bytes(&mut self, key: [u8; 4], size: u8) -> io::Result<Vec<u8>>;
    /// Writes raw bytes (command 6; root only).
    fn write_bytes(&mut self, key: [u8; 4], bytes: &[u8]) -> io::Result<()>;
}

/// One CPU performance level (`hw.perflevelN.*`); macOS lists performance first.
#[derive(Clone, PartialEq, Debug)]
pub struct PerfLevel {
    pub core_type: CoreType,
    /// `hw.perflevelN.logicalcpu`.
    pub cpus: usize,
}

/// Cumulative ticks for one core (`host_processor_info`, `PROCESSOR_CPU_LOAD_INFO`).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct CpuTicks {
    pub user: u64,
    pub system: u64,
    pub idle: u64,
    pub nice: u64,
}

/// `host_statistics64(HOST_VM_INFO64)` page counts, plus `hw.memsize`.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct VmPages {
    pub page_size: u64,
    pub total_bytes: u64,
    pub free: u64,
    pub inactive: u64,
    pub speculative: u64,
    pub purgeable: u64,
}

/// `AppleSmartBattery` values in SI units (power positive when discharging, as on Fedora).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Battery {
    pub voltage: f64,
    pub current: f64,
    pub power: f64,
    pub temp: f64,
}

/// IOReport-derived clocks (MHz) and GPU busy percent since the previous call.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Clocks {
    /// Current clock of each cluster, by core type.
    pub cluster_mhz: Vec<(CoreType, f64)>,
    /// Highest DVFS state of each cluster (from `pmgr`).
    pub cluster_max_mhz: Vec<(CoreType, f64)>,
    pub gpu_mhz: Option<f64>,
    pub gpu_busy: Option<f64>,
    /// Neural Engine memory traffic (IOReport AMC "ANE RD" + "ANE WR"), bytes/s: ~0 idle,
    /// ~9 GB/s with Vision busy on it (j493). macOS gives no ANE power without powermetrics.
    pub ane_bytes_per_s: Option<f64>,
    /// DRAM traffic (IOReport AMC "DCS RD" + "DCS WR", the memory controllers; the per-client
    /// DCS channels add up to it), bytes/s.
    pub dram_bytes_per_s: Option<f64>,
}

/// Mach, sysctl, IORegistry and IOReport.
pub trait Host: Send {
    fn perf_levels(&mut self) -> io::Result<Vec<PerfLevel>>;
    /// One entry per logical CPU, in CPU-number order.
    fn cpu_ticks(&mut self) -> io::Result<Vec<CpuTicks>>;
    fn vm_pages(&mut self) -> io::Result<VmPages>;
    /// `vm.swapusage` used bytes.
    fn swap_used(&mut self) -> io::Result<u64>;
    /// `None`: no battery.
    fn battery(&mut self) -> io::Result<Option<Battery>>;
    fn clocks(&mut self) -> io::Result<Clocks>;
    /// The IODeviceTree root's `compatible` strings, then its `platform-name` (the SoC id).
    fn compatible(&mut self) -> io::Result<Vec<String>>;
}

/// `"F0Ac"` → `*b"F0Ac"`; `None` unless exactly 4 bytes.
pub fn fourcc(key: &str) -> Option<[u8; 4]> {
    key.as_bytes().try_into().ok()
}
