use crate::metric::{MetricInfo, Sample};
use crate::sysinfo::SystemInfo;

/// A source of sensor readings for one OS.
pub trait Backend: Send {
    /// (Re)discover every metric this machine exposes.
    fn discover(&mut self) -> Vec<MetricInfo>;
    /// Read current values; unreadable sensors are skipped, never panicked on.
    fn read(&mut self) -> Vec<Sample>;
    /// Metric ids that must be read every tick (curve inputs, CPU/GPU die temperatures, what
    /// the app shows by role, inputs to derived metrics). Backends may read other raw SMC keys
    /// less often (`smc_sensors::SLOW_EVERY`). Replaces the previous set and outlives
    /// rediscovery.
    fn keep_fresh(&mut self, _ids: &std::collections::HashSet<String>) {}
    /// What the machine is; refreshed at each rediscovery.
    fn system_info(&self) -> SystemInfo {
        SystemInfo::default()
    }
}
