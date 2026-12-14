# One-click setups Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Two Desktop icons, "Neural Engine setup" and "SiliconFan setup", replace thirteen launchers.

**Architecture:** Bash orchestrators that call the existing, tested scripts as subprocesses and decide from system state what to run.

**Tech Stack:** bash, Python unittest with PATH stubs and an `SF_ROOT` prefix (the existing harness in `packaging/linux/ane/tests/test_install.py`).

**Spec:** `docs/superpowers/specs/2026-12-04-one-click-setups-design.md`

## Global Constraints
- Every system path is prefixed with `$R` (`SF_ROOT`). Tests never touch the real system.
- The boot change keeps its YES prompt. Loads go through `ane-autoload.sh` (the crash guard).
- No Neural Engine controls in the fan app or the fan setup.
- Copy names: "Neural Engine setup", "SiliconFan setup".

## Review Focus
1. Running it twice on an up-to-date system: no DKMS rebuild, no `update-m1n1`, no second load. Test `test_setup_up_to_date_does_nothing_heavy`.
2. A fresh install whose DT node isn't live yet: no modprobe; tells the owner to restart. Test `test_setup_fresh_install_asks_for_restart`.
3. A failure in a sub-step stops the run, and nothing after it happens. Test `test_setup_update_failure_stops`.
4. Stdin runs out at the final prompt: closes without removing anything. Covered by every test that sends no REMOVE.
5. The SiliconFan setup when fan control is already active: no reboot offer. Test `test_fan_setup_no_reboot_when_active`.

---

### Task 1: Neural Engine setup
**Files:** create `packaging/linux/ane/neural-engine-setup.sh`; modify `ane-common.sh` (`SMOKE=${SF_SMOKE:-$DRV_SRC/packaging/omarchy-ane-smoke}`); tests in `packaging/linux/ane/tests/test_install.py`.
**Interfaces:** consumes `ane-setup.sh`, `install-ane.sh`, `update-ane-driver.sh`, `ane-autostart-on.sh`, `ane-autoload.sh`, `uninstall-ane.sh`, and `drv_ver` / `HOOK` / `PKG` from `ane-common.sh`.
- [ ] Tests:
  - `test_setup_not_rehearsed_stops_for_macos`: runs dnf, no dkms, says macOS.
  - `test_setup_fresh_install_asks_for_restart`: update-m1n1 runs, the service is enabled, no modprobe, says "restart".
  - `test_setup_up_to_date_does_nothing_heavy`
  - `test_setup_old_driver_is_updated`
  - `test_setup_loads_when_not_loaded`: modprobe with `pwgate_open=1`.
  - `test_setup_update_failure_stops`
  - `test_setup_remove`: REMOVE → `dkms remove`.
- [ ] RED, then the script, then GREEN. Commit.

### Task 2: SiliconFan setup
**Files:** create `packaging/linux/setup.sh`; tests in `packaging/linux/tests/test_setup.py`. Stubs: sudo (runs its argv), dnf, rpm, cargo, systemctl, reboot.
- [ ] Tests:
  - `test_fan_setup_order`: rpm check, then cargo build, then install.sh.
  - `test_fan_setup_skips_dnf_when_present`
  - `test_fan_setup_no_reboot_when_active`
  - `test_fan_setup_build_failure_stops`
  - `test_fan_setup_never_touches_ane`: no `ane` script is called.
- [ ] RED, then the script, then GREEN. Commit.

### Task 3: Launchers
- [ ] `git rm` the retired `.desktop` files. Repoint `siliconfan-ane-setup.desktop` and add `packaging/linux/siliconfan-setup.desktop`. Update the launcher tests. Run the whole suite. Commit.
- [ ] Put the two icons on the Desktop. Once the owner has run both, remove the thirteen old icons.
