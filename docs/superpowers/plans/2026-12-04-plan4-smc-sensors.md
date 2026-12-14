# Plan 4: Every SMC sensor on Linux (read-only module + discovery + Identify) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Expose every readable SMC sensor key on Asahi Linux. That brings CPU/GPU die temperatures and, once identified, CPU/GPU/ANE/DRAM power, into the daemon and app.

**Architecture:**
- **Kernel module `siliconfan_smc`:** a tiny read-only module that finds the `apple,smc` device and serves a two-command text protocol on `/dev/siliconfan_smc` (root only).
- **Daemon:** enumerates the keys, keeps the sensor-shaped numeric ones and decodes them each tick. It names them from a built-in table or from names the owner confirmed (stored in the config). The existing roles then light up the UI with no app change.
- **App:** an "Identify sensors" wizard generates CPU, GPU and memory load in the app itself, correlates every unnamed key with each phase, and saves the names the owner confirms.

**Tech Stack:** C (Linux kernel module, built by DKMS); Rust (core, backend-linux, daemon); Svelte 5/TypeScript (app), with Web Workers for CPU and memory load and WebGL2 for GPU load.

**Spec:** `docs/superpowers/specs/2026-12-03-siliconfan-gui-design.md`, section "Reading every SMC key (replaces the device-tree patch)". It extends `docs/superpowers/specs/2026-12-02-siliconfan-design.md`.

## Facts found (checked on this Mac, kernel 7.3.4-401.asahi.fc44.aarch64+16k)

- **`macsmc` exports these symbols:**
  - `apple_smc_read`, `apple_smc_get_key_by_index` and `apple_smc_get_key_info`;
  - `struct apple_smc` (with `u32 key_count`) is public in `include/linux/mfd/macsmc.h`;
  - every call takes `smc->mutex` inside the driver.
- **Key info flags:**
  - `APPLE_SMC_READABLE` (bit 7), `APPLE_SMC_WRITABLE` (bit 6), `APPLE_SMC_FUNCTION` (bit 4).
  - Type is a FourCC: `flt `, `ioft` (48.16 fixed), `ui8 `…`ui64`, `si8 `…`si64`, `flag`, `ch8*`, `hex_`.
  - Values are raw little-endian bytes. The mainline hwmon driver reads `flt` as a native u32 and `ioft` as a native u64 / 65536.
- **The SMC device:** DT node `/soc/smc@23e400000`, compatible `apple,t8112-smc apple,smc`. The macsmc driver stores `struct apple_smc *` with `dev_set_drvdata(&pdev->dev, smc)`.
- **Keys already exposed by `macsmc_hwmon`:** 12, listed in the DT as `/proc/device-tree/soc/smc@*/hwmon/*/apple,key-id`.
- **Module loading:** `sig_enforce=N`, no lockdown. `kernel-16k-devel-matched` (Asahi copr) and `dkms` (Fedora) are available but not installed.
- **Known M2 die-temperature keys** (Stats app, `Modules/Sensors/values.swift`, platform `m2Gen`):

  | Keys | Labels |
  |---|---|
  | `Tp1h` `Tp1t` `Tp1p` `Tp1l` | "CPU efficiency core 1–4" |
  | `Tp01` `Tp05` `Tp09` `Tp0D` `Tp0X` `Tp0b` `Tp0f` `Tp0j` | "CPU performance core 1–8" (a base M2 has 4) |
  | `Tg0f` `Tg0j` | "GPU 1", "GPU 2" |

  No power-key mapping is confirmed for Apple silicon, which is why Identify exists.

## Global Constraints

### Safety

- **The module never writes to the SMC.** It calls only `apple_smc_get_key_by_index`, `apple_smc_get_key_info` and `apple_smc_read`.
- **It reads only keys whose info has `READABLE` set and `FUNCTION` clear.** Any other key is refused with `!EPERM`.
- **`/dev/siliconfan_smc` is mode 0600 (root).** Only the daemon uses it.
- **The fan safety rules are unchanged:**
  - never below Apple;
  - a curve input that was seen and then disappears is lost → max fan;
  - Apple is restored on any exit.
- **A missing or failed module must never stop the daemon or boot.** Without it, the daemon runs exactly as today.

### Naming and protocol

- **Unknown keys are shown under their raw name,** e.g. "Tp0Y". Nothing is named by guess. Names come only from the built-in table (with a source comment) or from the owner's confirmation in Identify.
- **Metric ids are `smc.<KEY>`,** e.g. `smc.Tp01`. Groups and units come from the key's first letter:

  | First letter | Group / unit |
  |---|---|
  | `T` | Temperature °C |
  | `P` | Power W |
  | `I` | Current A |
  | `V` | Voltage V |

  Any other letter is not a sensor and isn't exposed.
- **Labels must keep working with the existing rules:**
  - die temperatures start with "CPU " / "GPU " (for `derive`);
  - confirmed power names are exactly "CPU Power", "GPU Power", "ANE Power", "DRAM Power" (for `roles::assign`).
- **Protocol compatibility:** `Config` gains `sensor_names` with `#[serde(default)]`; `SystemInfo` gains `smc` with `#[serde(default)]`. Old files and clients keep working.

### Performance and process

- **Budget:** the daemon's per-tick SMC batch read stays under 1 % of a core. Listing is rate-limited in the module (a `cond_resched()` each key and an `msleep(1)` every 64 keys).
- **Root steps** go through desktop launchers the owner double-clicks. Claude's shells cannot sudo.
- **Commits** end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

These are the five failure modes most likely to bite someone using this.

1. **No module (not installed, or the DKMS build failed on a new kernel).** The daemon runs as before. The app says "extra sensors module not loaded". No sensor counts as "lost", because it was never seen. Tests: Task 5 `no_device_means_no_smc_metrics`, Task 7 `missing_reason_names_module_state`.
2. **The device errors or vanishes mid-run.** The daemon keeps running. Affected keys stop reporting, so curves on them go lost → max fan, and `SystemInfo.smc` shows the error. Test: Task 5 `read_error_drops_samples_and_sets_status`.
3. **A key that isn't plain readable** (write-only, function, odd type such as `hex_`, `ch8*`, `sp78`, or a size that doesn't match its type) is never read or mis-decoded. Tests: Task 4 `unknown_types_and_bad_sizes_decode_to_none`, `list_keeps_only_sensor_shaped_numeric`; Task 3 live check that an unlisted key answers `!EPERM`.
4. **Identify is cancelled, or finds nothing convincing.** Nothing is saved, and the config is unchanged until the owner presses Save on confirmed rows. Tests: Task 7 `no_candidate_below_threshold`, `cancel_saves_nothing`.
5. **A confirmed name collides with an existing label rule** (two keys both confirmed as "CPU Power"). Both keep that role; the UI shows both series; `roles` stays stable. Test: Task 6 `two_keys_may_share_a_confirmed_role`.

---

## File Structure

```
kmod/siliconfan_smc/
  siliconfan_smc.c     NEW  read-only misc device: "list" / "read K…" text protocol
  Makefile             NEW  obj-m, builds against /lib/modules/$(KVER)/build
  dkms.conf            NEW  PACKAGE_NAME=siliconfan-smc PACKAGE_VERSION=0.1 AUTOINSTALL=yes
crates/core/src/
  smc.rs               NEW  protocol line parsing, value decoding, sensor selection
  smc_keys.rs          NEW  built-in key → label table (sourced)
  config.rs            + sensor_names
  roles.rs             + apply_sensor_names
  sysinfo.rs           + SmcStatus
crates/backend-linux/src/
  smc.rs               NEW  SmcPort trait, DevSmc (/dev/siliconfan_smc), SmcSensors discovery/read
  lib.rs               wire SmcSensors into LinuxBackend
crates/daemon/src/server.rs  apply sensor names in State::info()
app/src/lib/correlate.ts     NEW  phase correlation → candidates (pure)
app/src/lib/load.ts          NEW  CPU/memory workers, WebGL2 GPU load
app/src/lib/load.worker.ts   NEW
app/src/sheets/IdentifySheet.svelte  NEW  wizard
app/src/sheets/SensorsSheet.svelte   + "Identify sensors" button, smc status line
app/src/App.svelte / Sidebar.svelte  missing-sensor reasons from SystemInfo.smc
packaging/linux/module-setup.sh, module-test.sh  NEW (launchers)
packaging/linux/install.sh / uninstall.sh       + DKMS
```

---

### Task 1: One-click module build setup

**Files:**
- Create: `packaging/linux/module-setup.sh`
- Create: `~/Desktop/SiliconFan module setup.desktop`

**Interfaces:**
- Produces: `kernel-16k-devel-matched` and `dkms` installed. `/lib/modules/$(uname -r)/build` exists.

- [ ] **Step 1: Write the script and launcher.**
  - The script runs `sudo dnf install -y kernel-16k-devel-matched dkms`, then prints `ls -d /lib/modules/$(uname -r)/build` and waits for Enter.
  - The launcher follows the same `konsole -e` pattern as `dev-setup.sh`.
  - On failure, the script names the step.
- [ ] **Step 2: Check it parses.** Run `bash -n packaging/linux/module-setup.sh`. Expected: exit 0.
- [ ] **Step 3: Commit, then ask the owner to double-click it.** Continue with Task 4 meanwhile, since it doesn't need headers. Before Task 2, check with `test -d /lib/modules/$(uname -r)/build && echo ok`.

---

### Task 2: The kernel module (read-only, root-only)

**Files:**
- Create: `kmod/siliconfan_smc/siliconfan_smc.c`, `kmod/siliconfan_smc/Makefile`, `kmod/siliconfan_smc/dkms.conf`

**Interfaces:**
- Produces the device `/dev/siliconfan_smc`, a misc device with mode 0600. Protocol: write one command (≤ 4 KiB), then read the response until EOF. Each `write` replaces the response.
  - **`list\n`:** one line per key that is READABLE and not FUNCTION, in index order: `KEY TYPE SIZE\n`. TYPE has spaces replaced by `_`, e.g. `Tp01 flt_ 4`. The first line is `#count N` (the total number of SMC keys).
  - **`read K1 K2 …\n`:** up to 256 keys. One line per key, in request order: `K1 0a1b2c3d\n` (lowercase hex of the raw bytes), or `K1 !EPERM` (not in the allowed set), or `K1 !E<errno>` (read failed).
  - **Anything else:** the response is `!EINVAL`.
- **Allowed set:** a sorted array of `{u32 key, u8 size}` built at the first `list` (or lazily on the first `read`) under a module mutex. `read` uses the cached size, so there's no per-read `get_key_info`.

- [ ] **Step 1: Write the module.** The non-obvious parts are fixed here:

```c
// init: find the SMC the same way its driver registered it
np = of_find_compatible_node(NULL, NULL, "apple,smc");
pdev = np ? of_find_device_by_node(np) : NULL;   // holds a device ref until exit
of_node_put(np);
smc = pdev ? platform_get_drvdata(pdev) : NULL;
if (!smc) { if (pdev) put_device(&pdev->dev); return -ENODEV; }

// building the allowed set: read-only calls only
for (i = 0; i < smc->key_count; i++) {
    if (apple_smc_get_key_by_index(smc, i, &key) < 0) continue;
    if (apple_smc_get_key_info(smc, key, &info) < 0) continue;
    if (!(info.flags & APPLE_SMC_READABLE) || (info.flags & APPLE_SMC_FUNCTION)) continue;
    if (info.size == 0 || info.size > 32) continue;
    /* append {key, size, type} */
    cond_resched();
    if ((i & 63) == 63) msleep(1);
}
```

  - Responses are built into a per-open `kmalloc` buffer of at most 64 KiB, and `read` serves it with `simple_read_from_buffer`.
  - `MODULE_LICENSE("Dual MIT/GPL")`, `MODULE_SOFTDEP("pre: macsmc")`, `MODULE_DESCRIPTION("SiliconFan read-only SMC sensor access")`.
  - Key strings must be exactly 4 printable ASCII characters; anything else gets `!EINVAL` for that key.
- [ ] **Step 2: Write the Makefile and dkms.conf.**
  - Makefile: `obj-m := siliconfan_smc.o`; `KVER ?= $(shell uname -r)`; target `all: $(MAKE) -C /lib/modules/$(KVER)/build M=$(CURDIR) modules`.
  - dkms.conf: `PACKAGE_NAME="siliconfan-smc"`, `PACKAGE_VERSION="0.1"`, `BUILT_MODULE_NAME[0]="siliconfan_smc"`, `DEST_MODULE_LOCATION[0]="/extra"`, `AUTOINSTALL="yes"`.
- [ ] **Step 3: Compile as the user with warnings as errors.** Run `cd kmod/siliconfan_smc && make KCFLAGS=-Werror 2>&1 | tail -3 && modinfo ./siliconfan_smc.ko | grep -E 'depends|description'`. Expected: it builds, and `depends: macsmc`.
- [ ] **Step 4: Commit** with message `feat(kmod): read-only siliconfan_smc module`. Also add `kmod/**/*.ko *.o *.mod* modules.order Module.symvers .*.cmd` to `.gitignore`.

---

### Task 3: Live module smoke test (owner runs it)

**Files:**
- Create: `packaging/linux/module-test.sh`
- Create: `~/Desktop/SiliconFan module test.desktop`

**Interfaces:**
- Consumes: the Task 2 `.ko` and protocol.

- [ ] **Step 1: Write the test script.**
  1. `sudo insmod kmod/siliconfan_smc/siliconfan_smc.ko`.
  2. Open the device with `exec 3<>/dev/siliconfan_smc` and run `list`; print the `#count` line and the number of listed keys.
  3. `read Tp01 Tp05 Tg0f PSTR ZZZZ`, then print the response. Expected: hex for the existing keys, and `ZZZZ !EPERM` for the made-up key.
  4. Save the full list to `~/siliconfan-smc-keys.txt` (readable by the owner).
  5. `sudo rmmod siliconfan_smc`, then wait for Enter.

  If any step fails, it runs `rmmod` anyway and says which step failed.
- [ ] **Step 2: Check it parses.** Run `bash -n`. Expected: exit 0.
- [ ] **Step 3: Owner runs "SiliconFan module test".** Then check its output in `~/siliconfan-smc-keys.txt`:
  - Expected: `#count` above 500, and at least 100 listed `T`/`P` keys.
  - `PSTR`'s value decoded as `flt` must be within ±1 W of `hwmon … total-system-power`, using a quick Python one-liner on the hex.
  - `dmesg | tail` shows no SMC errors.

  If any of these fails, stop and fix the module before Task 5.
- [ ] **Step 4: Commit** with message `test(kmod): live smoke test launcher`, and note the counts in the plan's Outcome section.

---

### Task 4: Core: protocol parsing, decoding, selection, key table

**Files:**
- Create: `crates/core/src/smc.rs`, `crates/core/src/smc_keys.rs`. Register both in `crates/core/src/lib.rs`.

**Interfaces:**
- Produces in `smc.rs`:

  ```rust
  pub struct ListedKey { pub key: String, pub ty: String /* 4 chars, '_'→' ' restored */, pub size: u8 }

  /// Ignores '#' lines and malformed lines.
  pub fn parse_list(text: &str) -> Vec<ListedKey>;

  /// Missing or '!' entries are absent.
  pub fn parse_read(text: &str) -> HashMap<String, Vec<u8>>;

  /// flt (f32 LE, 4 bytes); ioft (u64 LE / 65536, 8 bytes);
  /// ui8/ui16/ui32/ui64 and si8/si16/si32/si64 (LE, matching size); flag (1 byte, 0/1).
  /// Anything else, or a size mismatch → None. Non-finite → None.
  pub fn decode(ty: &str, bytes: &[u8]) -> Option<f64>;

  /// From the key's first letter (T/P/I/V); None for others.
  pub fn sensor_kind(key: &str) -> Option<(Group, Unit)>;

  /// Sensor-shaped, numeric type, not in `skip` (the DT hwmon keys).
  pub fn select(listed: &[ListedKey], skip: &HashSet<String>) -> Vec<ListedKey>;
  ```

- Produces in `smc_keys.rs`: `pub fn known_label(soc: Option<&str>, key: &str) -> Option<&'static str>`.
  - For `t8112` (and the other M2s, `t6020`/`t6021`/`t6022`), it returns the Stats `m2Gen` die keys from Facts, prefixed so they start with "CPU " / "GPU ". For example, `Tp01` → "CPU performance core 1" and `Tg0f` → "GPU 1".
  - Put a source comment with the Stats file path above the table.
  - Unknown → `None`.

- [ ] **Step 1: Write failing tests:**
  - `parse_list_reads_keys_and_skips_count`: `"#count 1234\nTp01 flt_ 4\nbad\nPSTR flt_ 4\n"` gives 2 keys, with `ty == "flt "`.
  - `parse_read_maps_hex_and_drops_errors`: `"Tp01 0000c842\nZZZZ !EPERM\n"` gives `{Tp01: [0,0,0xc8,0x42]}`.
  - `decode_flt_and_ioft`: `decode("flt ", &100f32.to_le_bytes()) == Some(100.0)`, and `decode("ioft", &(3u64 << 16).to_le_bytes()) == Some(3.0)`.
  - `unknown_types_and_bad_sizes_decode_to_none`: `"hex_"`, `"ch8*"`, `"sp78"`, `flt` with 2 bytes, and a NaN `flt` all give `None`.
  - `list_keeps_only_sensor_shaped_numeric`: from `[Tp01 flt, PSTR flt, F0Ac flt, TB0T flt, Tz00 hex_, #KEY ui32]` with skip `{TB0T}`, it keeps `[Tp01, PSTR]`.
  - `known_m2_labels`: `known_label(Some("t8112"), "Tp1h") == Some("CPU efficiency core 1")`; `known_label(Some("t8112"), "Tg0j") == Some("GPU 2")`; `known_label(Some("t9999"), "Tp01") == None`.
- [ ] **Step 2: Run them.** Run `cargo test -p siliconfan-core smc`. Expected: compile failure.
- [ ] **Step 3: Implement** the signatures above.
- [ ] **Step 4: Run the suite.** Run `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`. Expected: pass.
- [ ] **Step 5: Commit** with message `feat(core): SMC protocol parsing, decoding and M2 key labels`.

---

### Task 5: Backend: discover and read SMC sensors

**Files:**
- Create: `crates/backend-linux/src/smc.rs`
- Modify: `crates/backend-linux/src/lib.rs`, `crates/core/src/sysinfo.rs`

**Interfaces:**
- Consumes: Task 4's `parse_list`, `parse_read`, `decode`, `select`, `known_label`, `sensor_kind`.
- Produces:
  - In `sysinfo.rs`: `pub enum SmcStatus { NotLoaded, Active { keys: usize }, Error { message: String } }`, serde-tagged `state`, default `NotLoaded`. `SystemInfo` gains `#[serde(default)] pub smc: SmcStatus`.
  - In `smc.rs`:
    - `pub trait SmcPort: Send { fn command(&mut self, cmd: &str) -> io::Result<String>; }`
    - `pub struct DevSmc` (opens `/dev/siliconfan_smc` read-write per command: write, then read to EOF).
    - `pub fn open_dev(path: &Path) -> Option<DevSmc>`: `None` if the path doesn't exist.
    - `pub struct SmcSensors` with:
      - `discover(port: &mut dyn SmcPort, soc: Option<&str>, skip: &HashSet<String>) -> io::Result<SmcSensors>`;
      - `infos(&self) -> Vec<MetricInfo>`: ids `smc.<KEY>`, label from `known_label`, else the raw key;
      - `read(&self, port: &mut dyn SmcPort) -> io::Result<Vec<Sample>>`: one `read` command with every selected key;
      - `count(&self) -> usize`.
    - `pub fn dt_hwmon_keys(dt: &Path) -> HashSet<String>`: the `apple,key-id` values under `soc/smc@*/hwmon/*`, NUL-trimmed.
- **`LinuxBackend` wiring:**
  - `LinuxBackend::new` keeps a `smc_path: PathBuf` (default `/dev/siliconfan_smc`; tests set a fake through a constructor variant).
  - `discover()`: if no SMC is open yet, try `open_dev`, then `SmcSensors::discover`, and record `SmcStatus`. Errors set `Error { message }` and never fail discovery.
  - `read()`: appends SMC samples. A read error sets `Error`, drops the SMC handle (retried at the next rediscovery) and returns the other samples.
  - `system_info()` includes `smc`.
- **Tests use** `struct FakeSmc { list: String, values: HashMap<String, Vec<u8>>, fail_reads: bool }`, which implements `SmcPort`.

- [ ] **Step 1: Write failing tests:**
  - `discover_names_known_and_raw_keys`: fake list `Tp01 flt_ 4`, `Tz9Q flt_ 4`, `PSTR flt_ 4`, with skip `{PSTR}` and soc `t8112`, gives infos `smc.Tp01` "CPU performance core 1" (Temperature, Celsius) and `smc.Tz9Q` labelled "Tz9Q"; no PSTR.
  - `read_decodes_values`: `Tp01` = `55f32` gives a sample `smc.Tp01` = 55.0.
  - `no_device_means_no_smc_metrics`: a `LinuxBackend` whose smc path doesn't exist gives no `smc.*` infos and `system_info().smc == NotLoaded`.
  - `read_error_drops_samples_and_sets_status`: after a successful discover, `fail_reads = true` gives `read()` with no `smc.*` samples (other samples still present) and `smc` = `Error { .. }`.
  - `dt_hwmon_keys_reads_fixture`: a DT fixture with `soc/smc@0/hwmon/power-PSTR/apple,key-id` = `"PSTR\0"` gives `{PSTR}`.
- [ ] **Step 2: Run them.** Run `cargo test -p siliconfan-backend-linux smc`. Expected: compile failure.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the suite.** Run `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`. Expected: pass.
- [ ] **Step 5: Commit** with message `feat(linux): SMC sensors via siliconfan_smc, status in system info`.

---

### Task 6: Confirmed sensor names in Config; daemon applies them

**Files:**
- Modify: `crates/core/src/config.rs`, `crates/core/src/roles.rs`, `crates/daemon/src/server.rs`

**Interfaces:**
- Produces:
  - In `config.rs`: `pub struct SensorName { pub label: String }`. `Config` gains `#[serde(default)] pub sensor_names: BTreeMap<String /* SMC key */, SensorName>`.
  - `validate`: each key is exactly 4 printable ASCII characters and each label is 1–64 characters after trimming. Error text names the key.
  - In `roles.rs`: `pub fn apply_sensor_names(info: &mut [MetricInfo], names: &BTreeMap<String, SensorName>)`. It replaces the label of `smc.<KEY>`. `assign` then derives roles from labels (it already maps "CPU Power"/"GPU Power"/"ANE Power"/"DRAM Power").
  - In `server.rs` `State::info()`: call `apply_sensor_names` with `self.config.sensor_names` before `roles::assign`. `derive` runs on labels too, so `State` must apply names before `derive` in the sample loop. Apply them to the `discovered` copy used by `derive`.

- [ ] **Step 1: Write failing tests:**
  - `config::tests::sensor_names_roundtrip_and_validate`: a TOML `[sensor_names.Tp0Y] label = "CPU Power"` loads; a 5-character key gives Err naming it; an empty label gives Err.
  - `roles::tests::confirmed_name_sets_label_and_role`: info `smc.Tp0Y` labelled "Tp0Y", with names `{Tp0Y: "CPU Power"}` applied, gives label "CPU Power" and role `power.cpu`.
  - `roles::tests::two_keys_may_share_a_confirmed_role`: two keys both named "GPU Power" both get role `power.gpu`.
  - Daemon `tests/server.rs::confirmed_names_reach_metrics_and_derive`: a fake backend with `smc.Tq01` (Temperature) and config `sensor_names {Tq01: "CPU die 1"}` gives GetMetrics info with label "CPU die 1", and `cpu.die.max` is present.
- [ ] **Step 2: Run them.** Run `cargo test --workspace`. Expected: failures or compile errors.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the suite.** Run `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`. Expected: pass.
- [ ] **Step 5: Commit** with message `feat: owner-confirmed SMC sensor names in config`.

---

### Task 7: App: Identify sensors wizard and honest missing-sensor reasons

**Files:**
- Create: `app/src/lib/correlate.ts` (+ test), `app/src/lib/load.ts`, `app/src/lib/load.worker.ts`, `app/src/sheets/IdentifySheet.svelte` (+ test)
- Modify: `app/src/lib/ipc.ts` (`SmcStatus`, `Config.sensor_names`), `app/src/lib/ui.svelte.ts` (`Sheet` adds `"identify"`), `app/src/sheets/SensorsSheet.svelte`, `app/src/App.svelte`, `app/src/components/Sidebar.svelte`, `app/src/lib/mock.ts`

**Interfaces:**
- **`correlate.ts`:**
  - `export interface Phase { kind: "idle" | "cpu" | "gpu" | "mem"; from: number; to: number }`
  - `export interface Candidate { key: string; kind: "cpu" | "gpu" | "mem"; family: "power" | "temp"; r: number; suggested: string }`
  - `export function candidates(series: Record<string /* smc key */, { t: number[]; v: number[] }>, phases: Phase[]): Candidate[]`
  - **Algorithm:**
    - For each key and each load phase kind: Pearson r between the key's values and a 0/1 indicator (1 inside that phase, 0 inside idle phases; samples from other load phases are excluded).
    - Each key gets the kind with the highest r if r ≥ 0.6 **and** that r beats every other kind by ≥ 0.2.
    - `family` comes from the first letter: P → power, T → temp. Other letters are skipped.
    - `suggested` is "CPU Power" / "GPU Power" / "DRAM Power" for power, and "CPU die" / "GPU die" for temp. For temp, the key is added in parentheses so names stay unique, e.g. "CPU die (Tp0Y)".
    - Sorted by r, descending.
- **`load.ts`:**
  - `startCpu(): () => void`: one Worker per `navigator.hardwareConcurrency`, busy loop.
  - `startMem(): () => void`: 2 Workers copying 64 MiB `ArrayBuffer`s in a loop.
  - `startGpu(canvas: HTMLCanvasElement): () => void`: WebGL2 full-screen quad with a heavy fragment loop on a 1024×1024 canvas, redrawn every animation frame.
  - Each function returns a stop function.
- **`IdentifySheet`:**
  - Explains what it does (about 2 minutes; the fan may speed up; the app will be busy).
  - Phases: **idle 20 s → CPU 30 s → idle 15 s → GPU 30 s → idle 15 s → memory 30 s**, with a progress bar and the current phase name.
  - Cancel at any point stops all load and saves nothing.
  - At the end, fetches 2 min of history for all `smc.*` ids whose label is still a raw key, plus known-label keys (they serve as a sanity check), and shows `candidates`. Each row shows key, suggested name (editable), r and a checkbox (unchecked by default).
  - **Save** merges the checked rows into `config.sensor_names` (key → label) via `setConfig`. It's disabled without `canWrite`.
  - "No candidate below threshold" shows "Nothing clear enough — try again on AC power with other apps closed."
- **Missing-sensor reasons** (Sidebar ANE row, ChartPanel missing legends) come from `system.smc`:
  - `not_loaded` → "extra sensors module not loaded";
  - `error` → "extra sensors error: <message>";
  - `active` and role still missing → "run Identify sensors".
  - The GPU clock and memory bandwidth reasons stay "not on Linux yet".
  - The Sensors sheet header shows `SMC: N keys` / the status, with an **Identify sensors…** button.

- [ ] **Step 1: Write failing Vitest tests:**
  - `correlate.test.ts::cpu_power_key_found`: synthetic series where `PZ1C` = 2 + 10·cpuPhase + noise and `TZ2C` rises in the GPU phase gives `[{key:"PZ1C",kind:"cpu",family:"power",suggested:"CPU Power"}, {key:"TZ2C",kind:"gpu",family:"temp",suggested:"GPU die (TZ2C)"}]`, with r ≥ 0.6.
  - `no_candidate_below_threshold`: pure noise series give `[]`.
  - `ambiguous_key_is_dropped`: a key equally high in CPU and memory phases (margin < 0.2) gives `[]`.
  - `IdentifySheet.test.ts::cancel_saves_nothing`: with a spy `setConfig`, start then cancel gives a spy call count of 0, and the stop functions were called (mock `load.ts`).
  - `Sidebar.test.ts::missing_reason_names_module_state`: `system.smc = {state:"not_loaded"}` gives "extra sensors module not loaded"; `{state:"active",keys:400}` with no `power.ane` gives "run Identify sensors".
- [ ] **Step 2: Run them.** Run `cd app && npm test`. Expected: fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Visual check in the browser pane with the mock.**
  - Extend `mock.ts` with an `smc` status and a few `smc.*` keys whose values follow the load phases, so Identify can be exercised.
  - Run the wizard end to end at 1360×900 in the browser pane, confirm a candidate, and check that Save calls `setConfig` with `sensor_names`.
- [ ] **Step 5: Run all checks.** Run `cd app && npm test && npm run check`. Expected: pass.
- [ ] **Step 6: Commit** with message `feat(app): Identify sensors wizard; missing-sensor reasons from SMC status`.

---

### Task 8: DKMS install, uninstall and owner acceptance

**Files:**
- Modify: `packaging/linux/install.sh`, `packaging/linux/uninstall.sh`
- Create: `packaging/linux/siliconfan-smc.conf` (`/etc/modules-load.d`, contents `siliconfan_smc`)

**Interfaces:**
- **`install.sh`** (after the daemon files, before the service restart):
  - if `dkms` exists: copy `kmod/siliconfan_smc` to `/usr/src/siliconfan-smc-0.1`, then `dkms remove siliconfan-smc/0.1 --all 2>/dev/null`; `dkms add`, `dkms build`, `dkms install` for the running kernel; install the modules-load conf; `modprobe siliconfan_smc`.
  - Any failure prints "Note: extra sensors module not installed (<step>); everything else works." and continues.
  - Without dkms, it prints the same note naming "SiliconFan module setup".
- **`uninstall.sh`:** `modprobe -r siliconfan_smc`; `dkms remove siliconfan-smc/0.1 --all`; remove `/usr/src/siliconfan-smc-0.1` and the modules-load conf.

- [ ] **Step 1: Edit both scripts.** Run `bash -n` on each. Expected: exit 0.
- [ ] **Step 2: Owner runs "Install SiliconFan" (n to reboot).** Then check:
  - `lsmod | grep siliconfan_smc`;
  - `siliconfanctl metrics | grep -c '^Temperature.*CPU'` ≥ 4;
  - `siliconfanctl sysinfo` reaches the daemon.

  Expected: module loaded, die temperatures present.
- [ ] **Step 3: Kernel-update simulation.** Run `dkms status` and check `siliconfan-smc/0.1, <kver>: installed`. Then check that `/usr/lib/kernel/install.d/` contains a dkms hook, so future kernels rebuild automatically.
- [ ] **Step 4: Owner acceptance.** The owner opens SiliconFan and checks:
  1. The Temperature chart shows **CPU die** and **GPU die** lines.
  2. The default `cpu`/`gpu` curves are active in the Fans sheet. This changes fan behaviour: hot die temperatures now ramp the fan, which is the original goal.
  3. Sensors → **Identify sensors…** runs, offers candidates, and Save puts the CPU/GPU power lines on the Power chart.
  4. The ANE and DRAM rows show values if Identify found them; otherwise they say "run Identify sensors".
- [ ] **Step 5: Write the Outcome section** in this plan (key counts, which keys were confirmed, CPU cost of the batch read measured with the `treecpu.py` method from Plan 6a). **Commit** with message `build(linux): siliconfan_smc via DKMS; plan 4 outcome`.

---

## Rulings made while planning (deviations from the spec)

- **Full enumeration instead of the candidate-name sweep:** the running kernel exports `apple_smc_get_key_by_index`, so the module walks all `#KEY` keys. This is complete and makes far fewer SMC calls. The spec assumed no index function.
- **DKMS instead of akmods:** it's in Fedora, needs no RPM spec, and hooks kernel-install the same way. Cost if wrong: none for one machine.
- **No `/var/lib/siliconfan/keys.json` cache:** listing is done once per daemon start and rescan only when the module appears. Re-measure in Task 8. If listing costs more than 1 s, add the cache.
- **Identify generates load in the app** (Web Workers, WebGL2) rather than in the daemon. The GPU load needs a GPU context, which the root daemon shouldn't create. Names are saved in `Config.sensor_names`, which reuses SetConfig's admin check and atomic save.
