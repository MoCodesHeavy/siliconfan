//! Newline-delimited JSON protocol between `siliconfand` and its clients.
use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::control::FanMode;
use crate::curve::TargetDecision;
use crate::metric::{MetricInfo, Sample};
use crate::sysinfo::SystemInfo;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    GetMetrics,
    /// Points with `t >= since` (Unix seconds).
    GetHistory { id: String, since: u64 },
    GetConfig,
    SetConfig { config: Config },
    /// Stream a `Metrics` response every sample tick until disconnect.
    Subscribe,
    GetSystemInfo,
    /// May this connection change settings?
    CanWrite,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Status {
    MonitorOnly { reason: String },
    Auto,
    Controlling,
}

/// What the fan controller is doing and why.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct FanStatus {
    #[serde(default)]
    pub index: usize,
    pub mode: FanMode,
    pub decision: TargetDecision,
    /// Last Apple target seen (its target while in charge, else what it ran at take-over).
    #[serde(default)]
    pub apple_target: Option<f64>,
    #[serde(default)]
    pub min: f64,
    #[serde(default)]
    pub max: f64,
    #[serde(default)]
    pub ramp_hold_s: Option<u64>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Response {
    Metrics {
        t: u64,
        info: Vec<MetricInfo>,
        samples: Vec<Sample>,
        status: Status,
        /// One entry per fan, in order (empty when there's no fan or no fan control).
        #[serde(default)]
        fans: Vec<FanStatus>,
    },
    History { id: String, points: Vec<(u64, f64)> },
    Config { config: Config },
    SystemInfo { info: Box<SystemInfo> },
    CanWrite { allowed: bool },
    Ok,
    Error { message: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_json_shape() {
        let r = Request::GetHistory { id: "a".into(), since: 5 };
        assert_eq!(serde_json::to_string(&r).unwrap(), r#"{"type":"get_history","id":"a","since":5}"#);
        let back: Request = serde_json::from_str(r#"{"type":"get_metrics"}"#).unwrap();
        assert_eq!(back, Request::GetMetrics);
    }

    #[test]
    fn metrics_fan_field_defaults_when_missing() {
        let old = r#"{"type":"metrics","t":1,"info":[],"samples":[],"status":{"state":"auto"}}"#;
        match serde_json::from_str::<Response>(old).unwrap() {
            Response::Metrics { fans, .. } => assert!(fans.is_empty()),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn status_json_shape() {
        let s = Status::MonitorOnly { reason: "x".into() };
        assert_eq!(serde_json::to_string(&s).unwrap(), r#"{"state":"monitor_only","reason":"x"}"#);
    }
}
