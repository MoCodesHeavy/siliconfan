//! Per-OS paths and the admin group allowed to change settings.

#[cfg(target_os = "linux")]
mod paths {
    pub const DEFAULT_SOCKET: &str = "/run/siliconfan/siliconfan.sock";
    pub const DEFAULT_CONFIG: &str = "/etc/siliconfan/config.toml";
    /// `None`: stderr goes to the journal.
    pub const LOG_PATH: Option<&str> = None;
    pub const ADMIN_GROUP: &str = "wheel";
}

#[cfg(target_os = "macos")]
mod paths {
    pub const DEFAULT_SOCKET: &str = "/var/run/siliconfan/siliconfan.sock";
    pub const DEFAULT_CONFIG: &str = "/Library/Application Support/SiliconFan/config.toml";
    /// launchd sends stdout/stderr here (the plist's StandardErrorPath).
    pub const LOG_PATH: Option<&str> = Some("/Library/Logs/SiliconFan/siliconfand.log");
    pub const ADMIN_GROUP: &str = "admin";
}

pub use paths::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_paths_unchanged() {
        assert_eq!(DEFAULT_SOCKET, "/run/siliconfan/siliconfan.sock");
        assert_eq!(DEFAULT_CONFIG, "/etc/siliconfan/config.toml");
        assert_eq!(LOG_PATH, None);
        assert_eq!(ADMIN_GROUP, "wheel");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_paths() {
        assert_eq!(DEFAULT_SOCKET, "/var/run/siliconfan/siliconfan.sock");
        assert_eq!(DEFAULT_CONFIG, "/Library/Application Support/SiliconFan/config.toml");
        assert_eq!(LOG_PATH, Some("/Library/Logs/SiliconFan/siliconfand.log"));
        assert_eq!(ADMIN_GROUP, "admin");
    }
}
