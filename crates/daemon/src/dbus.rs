//! Read-only D-Bus face of the daemon, for the KDE taskbar widget: one method, `Snapshot`.
use std::collections::HashMap;

use zbus::zvariant::{OwnedValue, Value};

pub const NAME: &str = "io.github.mocodesheavy.SiliconFan1";
pub const PATH: &str = "/io/github/mocodesheavy/SiliconFan1";

pub use crate::server::SnapshotSource;

pub struct SnapshotIface(pub SnapshotSource);

#[zbus::interface(name = "io.github.mocodesheavy.SiliconFan1")]
impl SnapshotIface {
    /// Known values only (`fan_rpm`, `fan_max`, `cpu_die`, `temp_max`, `power_system`) plus `controlling`.
    fn snapshot(&self) -> HashMap<String, OwnedValue> {
        let s = (self.0)();
        let mut map: HashMap<String, OwnedValue> = s.pairs().into_iter().map(|(k, v)| (k.to_string(), OwnedValue::from(v))).collect();
        map.insert("controlling".into(), Value::from(s.controlling).try_into().expect("bool has no fds"));
        map
    }
}

/// Keeps `Snapshot` on the system bus for the daemon's life: retries while the bus is missing
/// (daemon up first) and reconnects after the bus restarts. Never returns; never affects the fan.
pub async fn serve_forever(src: SnapshotSource, retry: std::time::Duration) {
    let mut reported = false;
    loop {
        match serve(src.clone()).await {
            Ok(conn) => {
                eprintln!("siliconfand: on D-Bus as {NAME}");
                reported = false;
                // Ping the bus now and then; an error means it went away (restart): reconnect.
                loop {
                    tokio::time::sleep(retry).await;
                    let alive = match zbus::fdo::DBusProxy::new(&conn).await {
                        Ok(p) => p.get_id().await.is_ok(),
                        Err(_) => false,
                    };
                    if !alive {
                        eprintln!("siliconfand: lost D-Bus; reconnecting");
                        break;
                    }
                }
            }
            Err(e) => {
                if !reported {
                    eprintln!("siliconfand: no D-Bus yet ({e}); the taskbar widget waits, retrying");
                    reported = true;
                }
            }
        }
        tokio::time::sleep(retry).await;
    }
}

/// Serves `Snapshot` on the system bus once. An error here must never stop the daemon.
pub async fn serve(src: SnapshotSource) -> zbus::Result<zbus::Connection> {
    zbus::connection::Builder::system()?.name(NAME)?.serve_at(PATH, SnapshotIface(src))?.build().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use siliconfan_core::snapshot::Snapshot;
    use std::sync::Arc;

    #[test]
    fn iface_returns_present_values_and_controlling() {
        let iface = SnapshotIface(Arc::new(|| Snapshot { fan_rpm: Some(3000.), cpu_die: Some(55.), controlling: true, ..Snapshot::default() }));
        let map = iface.snapshot();
        let mut keys: Vec<&str> = map.keys().map(|k| k.as_str()).collect();
        keys.sort();
        assert_eq!(keys, vec!["controlling", "cpu_die", "fan_rpm"]);
        assert_eq!(f64::try_from(&map["fan_rpm"]).unwrap(), 3000.);
        assert_eq!(f64::try_from(&map["cpu_die"]).unwrap(), 55.);
        assert!(bool::try_from(&map["controlling"]).unwrap());
    }

    #[tokio::test]
    async fn keeps_retrying_while_the_bus_is_missing() {
        // SAFETY: same value as serve_failure_is_not_fatal; nothing else reads it.
        unsafe { std::env::set_var("DBUS_SYSTEM_BUS_ADDRESS", "unix:path=/nonexistent") };
        let task = tokio::spawn(serve_forever(Arc::new(Snapshot::default), std::time::Duration::from_millis(10)));
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert!(!task.is_finished(), "gave up instead of retrying");
        task.abort();
    }

    #[tokio::test]
    async fn serve_failure_is_not_fatal() {
        // SAFETY: the only test in this binary that touches this variable.
        unsafe { std::env::set_var("DBUS_SYSTEM_BUS_ADDRESS", "unix:path=/nonexistent") };
        assert!(serve(Arc::new(Snapshot::default)).await.is_err());
    }
}
