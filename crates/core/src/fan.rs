use crate::control::FanReading;

/// One controllable fan.
pub trait FanDevice: Send {
    fn read(&mut self) -> std::io::Result<FanReading>;
    /// Take manual control at `rpm` (must be within the fan's min..=max).
    fn set_manual(&mut self, rpm: f64) -> std::io::Result<()>;
    /// Hand control back to Apple's SMC.
    fn set_apple(&mut self) -> std::io::Result<()>;
}
