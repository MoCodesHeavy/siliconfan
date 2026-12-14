# One-click setups (Linux) — short design

Approved by the owner 2026-12-04 ("approve, build it").

## Intent
The owner wants the Neural Engine running all the time, and set up separately
from fan control: "these are separate things; I don't want to turn it on or off
from the fan menu." Two Desktop icons replace the thirteen bring-up and dev
launchers.

## Goals
- **Neural Engine setup** (`packaging/linux/ane/neural-engine-setup.sh`): one
  icon that works out what's missing and does only that.
  - Not set up: run the existing setup steps (packages, stock boot.bin backup,
    ESP copies). Without the macOS rehearsal marker, stop with the macOS
    instructions. With it, run the install (boot step with its YES prompt).
  - Installed but the driver version differs from `drv_ver`: run the driver
    update.
  - Always: switch auto-start on (idempotent).
  - Driver not loaded and the DT node present: load it now through
    `ane-autoload.sh` (the same crash guard as at boot). DT node missing (first
    install): say a restart is needed; auto-start loads it then.
  - Loaded but older than what's installed: say a restart picks it up.
  - Status: smoke result and `ane_stats`.
  - Final prompt: Enter closes; typing REMOVE runs the uninstall.
- **SiliconFan setup** (`packaging/linux/setup.sh`), fan control only. Runs as
  the user, sudo where needed:
  1. dnf install of the build tools and kernel headers, skipped when all are
     present;
  2. `cargo build --release -p siliconfan-daemon`;
  3. `sudo packaging/linux/install.sh`;
  4. offer a reboot only if `macsmc_hwmon` `fan_control` isn't `Y`.
  It never touches the Neural Engine.
- The fan app gets no Neural Engine control; it only shows the stats (already
  built).
- Desktop clean-up only after both setups have run once: remove the 8 Neural
  Engine launchers, "Install SiliconFan", "SiliconFan dev setup", "module
  setup", "module test" and "crash test". Keep the owner's other icons.

## Non-goals
macOS (its own project next). New fan features. Any change to how the driver
loads.

## Approaches
- **Chosen: orchestrate the existing tested scripts.** Run them as
  subprocesses with `SF_NO_PAUSE=1`, each checked by exit code. This reuses
  their tests and safety checks.
- Rewrite everything into one script. Rejected: it duplicates tested logic.
- Controls inside the app. The owner rejected this.

## Calls made by Claude
- Repo `.desktop` files for the retired launchers are deleted.
  `siliconfan-ane-setup.desktop` is repointed to the new script and renamed
  "Neural Engine setup".
- `ane-load.sh`, `ane-unload.sh` and the on/off scripts stay as tools (the
  setup uses some of them). Only their icons go.
- The smoke-test path can be overridden by `SF_SMOKE` (tests).
