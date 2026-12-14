# SiliconFan

Fan control and sensor monitoring for Apple Silicon Macs, on Asahi Linux (macOS version in progress). It offers a FanControl-style curve editor, Power Gadget-style graphs of every sensor, and a live panel widget. Tested on a MacBook Pro 13" M2 (j493) with Fedora Asahi.

**Status: alpha, Linux.** Version 0.2.0.

## What it does on Linux
- **Fan control.** Temperature and power curves decide the fan speed. SiliconFan never runs the fan slower than Apple's own choice. A lost sensor sends the fan to maximum, and Apple's control comes back when the service stops.
- **CPU.** Per-cluster clocks and per-core load bars. Die temperatures and power come from a read-only SMC module.
- **GPU (new in 0.2).**
  - Usage %, measured from the kernel's GPU job scheduling through a private trace session.
  - Die temperature, from six sensors measured on the M2.
  - Power.
  - A 30-second usage strip in the sidebar and a GPU usage chart.
  - The fan's GPU curve now responds to GPU heat.
  - The GPU clock isn't exposed on Linux; it will show on macOS.
- **Neural Engine (new in 0.2).** Load %, jobs per second and a 30-second strip, through the experimental `ane_t6021` driver (see Neural Engine setup).
- **Memory, power and battery** readings. Every sensor can be pinned onto the charts, and readings can be recorded to CSV.
- **Mini modes.** Tray icon, a floating mini window, and a KDE Plasma 6 panel widget.

## Install (Fedora Asahi)
Two separate one-click setups, each with a Desktop icon:
- **SiliconFan setup** (`packaging/linux/setup.sh`): fan control, sensors and the app. It installs the build tools if needed, builds everything, and runs `sudo packaging/linux/install.sh`.
- **Neural Engine setup** (`packaging/linux/ane/neural-engine-setup.sh`): optional and experimental. It builds the Neural Engine driver with DKMS and loads it at every boot behind a crash guard. To skip it for one boot, add `siliconfan_ane=off` to the kernel command line.

Uninstall: `sudo packaging/linux/uninstall.sh` (and `packaging/linux/ane/uninstall-ane.sh` for the Neural Engine).
