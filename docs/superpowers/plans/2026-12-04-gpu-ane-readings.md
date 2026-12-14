# GPU and Neural Engine readings Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Give the GPU and Neural Engine CPU-like readings on Linux: usage, temperature and power, a 30 s bar strip in the sidebar, and charts.

**Architecture:**
- The daemon gets a GPU usage reader, `backend-linux/src/gpu.rs`. It reads the kernel's `gpu_scheduler` run/done trace events from a private tracefs instance.
- The core names the six Tg GPU temperature keys, and the existing derive step then produces `gpu.die.max`.
- The app shows a sidebar row and a 30 s strip for the GPU and the Neural Engine, and adds a GPU usage chart.

**Tech Stack:** Rust (crates core, backend-linux), Svelte 5 + TypeScript (app), vitest, cargo test.

**Spec:** `docs/superpowers/specs/2026-12-04-gpu-ane-readings-design.md`

## Global Constraints
- Ids are shared with the macOS session: `gpu.load` (role `load.gpu`), and `gpu.freq` (role `clock.gpu`, macOS only).
- Read-only toward the GPU and the SMC. Global tracing is never touched; only the instance `siliconfan-gpu` is.
- Tg names apply to t8112 only. The labels are "GPU die 1" to "GPU die 6", for Tg0e, Tg0f, Tg0m, Tg0n, Tg0q, Tg0r, in that order.
- UI: no gradients, no CSS animations, no canvas shadowBlur.
- Work happens in the worktree `/home/mo/Ai/siliconfan-gpu`, branch `gpu-ane-readings`. The main checkout is shared with the Mac session.

## Review Focus
1. Lost "done" events (trace buffer overrun, or a GPU reset): usage must not stick at 100 %. A fence in flight longer than 5 s is dropped. Test `stale_inflight_dropped`.
2. Daemon killed without cleanup: the next start removes the stale instance and starts clean. Test `open_removes_stale_instance`.
3. A kernel without the gpu_scheduler events, or a non-root dev run: no `gpu.load` metric and no error spam. Test `no_events_no_gpu_metric`.
4. Both trace formats: newer `fence=CTX:SEQ` and older `fence=0xPTR`. Test `parses_both_fence_formats`.
5. A GPU row with only some readings (no temp yet, or no power): the line shows what exists, with no "undefined". Test `gpuLine_partial`.

---

### Task 1: Name the GPU temperature keys
**Files:** modify `crates/core/src/smc_keys.rs`.
- [ ] Test `t8112_gpu_die_names`: `known_label(Some("t8112"), "Tg0e") == Some("GPU die 1")` and `"Tg0r" → "GPU die 6"`. `known_label(Some("t8103"), "Tg0e") == None`.
  - Update `unmeasured_keys_stay_unnamed` to drop `Tg0f` from its list, and fix its comment.
- [ ] RED, then add `const T8112_GPU_DIE: [&str; 6]` with a comment giving the measurement: GPU load 4× vkcube at 2 W gave +10 °C; CPU load at 10 W gave +4 °C (2026-12-04). GREEN.
- [ ] Test in `crates/core/src/derive.rs` (or reuse an existing one) that "GPU die 1" temperatures produce `gpu.die.max`. It probably passes already, since derive uses the "GPU " prefix; confirm. Commit.

### Task 2: GPU busy tracker (pure)
**Files:** create `crates/backend-linux/src/gpu.rs` (declare `pub mod gpu;` in lib.rs).
**Produces:**
- `pub struct BusyTracker` with `pub fn feed(&mut self, line: &str)`.
- `pub fn take_load(&mut self, now_s: f64) -> Option<f64>`: % busy since the last take. `None` on the first call.
- `pub fn parse_event(line: &str) -> Option<(f64, Ev)>`, where `enum Ev { Run(String), Done(String) }`.
- `pub fn gpu_infos() -> Vec<MetricInfo>`: `gpu.load` "GPU usage", Group::Load, Unit::Percent, role `load.gpu`.

Line shape (trace with clock mono): `  vkcube-123 [002] ..... 1234.567890: drm_sched_job_run: dev=…, fence=5:42, ring=…`. Done lines: `… 1234.568: drm_sched_job_done: fence=5:42 signaled`. The fence key is the token after `fence=`, up to `,` or a space.

Busy is the union of in-flight intervals:
- On Run, when the in-flight count goes 0→1, set `busy_start = ts`.
- On Done of a known fence, when the count goes 1→0, add `ts - busy_start`.
- `take_load(now)` adds the open interval up to `now`, resets the start to `now`, and returns `busy / (now - last_take) * 100`, clamped to 0–100.
- Any fence older than 5 s at `take_load` is dropped.

- [ ] Tests:
  - `parses_both_fence_formats`
  - `ignores_other_lines`
  - `overlapping_jobs_count_once`: run A at 1.0, run B at 1.2, done A at 1.5, done B at 1.6, take at 2.0 after a take at 1.0 → 60 %.
  - `open_job_counts_up_to_now`
  - `done_without_run_ignored`
  - `stale_inflight_dropped`: a run with no done, takes at +1 s through +7 s → load is 0 from the take after 5 s.
  - `first_take_none`
- [ ] RED → implement → GREEN. Commit.

### Task 3: Trace instance plumbing and daemon wiring
**Files:** modify `gpu.rs`, `crates/backend-linux/src/lib.rs`, `packaging/linux/siliconfand.service`.
**Produces:** `pub struct GpuTrace` with:
- `pub fn open(tracing: &Path) -> Option<GpuTrace>`
- `pub fn read_load(&mut self) -> Option<f64>`
- `impl Drop`

Behaviour:
- `open` returns `None` unless `tracing/events/gpu_scheduler/drm_sched_job_run/enable` exists. If `tracing/instances/siliconfan-gpu` exists, it tries rmdir first; a failure is ignored.
- It then creates the instance and writes `mono` to `trace_clock`, `1` to both events' `enable`, and `1` to `tracing_on`.
- It opens `trace_pipe` with O_NONBLOCK.
- `read_load` reads until EAGAIN or EOF, feeds the lines, and calls `take_load(CLOCK_MONOTONIC seconds)`.
- Drop writes `0` to `tracing_on` and to the enables, then rmdirs the instance.
- LinuxBackend:
  - Gets `gpu: Option<GpuTrace>` and `tracing: PathBuf` (`sys/kernel/tracing`).
  - `discover`: if it's `None`, it tries `open`, and adds `gpu_infos()` when it's `Some`.
  - `read`: pushes `gpu.load` when `read_load` gives a value.
- The service file gets `-/sys/kernel/tracing` added to `ReadWritePaths`.
- [ ] Tests, with a tempdir as the fake tracefs:
  - `no_events_no_gpu_metric`
  - `open_writes_instance_settings`: trace_clock is "mono", the enables are "1".
  - `open_removes_stale_instance`
  - `drop_removes_instance`
  - `backend_reports_gpu_load`: pre-write trace_pipe lines, then two reads → a `gpu.load` sample.
  - A packaging test in `packaging/linux/tests/` that the service file contains `-/sys/kernel/tracing`.
- [ ] RED → implement → GREEN. Run `cargo test --workspace`. Commit.

### Task 4: App readings
**Files:**
- create `app/src/lib/accel.ts` (+ `accel.test.ts`) and `app/src/components/UsageStrip.svelte`;
- modify `app/src/components/Sidebar.svelte`, `app/src/App.svelte`, `app/src/lib/ane.ts` (+ test) and `app/src/lib/mock.ts`.

**Produces:**
- `stripBars(v: number[], n = 30): number[]`: the last n values clamped to 0–100, left-padded with 0 to length n.
- `gpuLine(cores?: number, tempC?: number, powerW?: number): string`: the parts that exist, joined with " · ". For example "10-core · 47 °C · 2.1 W". Uses `fmtNum`.
- `aneLine(cores: number, tops: number, jobsPerS?: number): string`: "16-core · 15.8 TOPS · 3 jobs/s".
- `aneHeadline` loses its power `sub` argument.

UI details:
- GPU row:
  - Header: "GPU · {generation}", with `load.gpu` % on the right, or the tag "usage needs the daemon" when it's missing.
  - The `gpuLine` from sys.gpu.cores, `gpu.die.max` and `power.gpu`.
  - A `UsageStrip` of `load.gpu`.
- ANE row:
  - `aneHeadline(load)`.
  - The `aneLine`, with jobs/s computed from the `ane.jobs` delta over the last two samples.
  - A `UsageStrip` of `ane.load`.
- `UsageStrip` props: `{ id?: string; color: string }`. It renders the CPU-bar style: a 34 px grid with 3 px gaps. Its data is `store.series(id, store.now - 30).v`.
- App.svelte:
  - New ChartPanel "GPU", percent, wants `[{ role: R.loadGpu, label: "Usage", color: "--gpu", fill: true, missing: "daemon can't trace the GPU" }]`.
  - The Clocks GPU want loses `missing`, so it's hidden when absent.
- mock.ts gets `gpu.load` with role `load.gpu`.
- [ ] Tests (vitest):
  - `stripBars` pads, clamps and trims.
  - `gpuLine_partial`: `gpuLine(10, undefined, 2.1) === "10-core · 2.1 W"` and `gpuLine() === ""`.
  - `aneLine` with and without jobs/s.
  - `aneHeadline(undefined)` gives the "driver not loaded" tag.
- [ ] RED → implement → GREEN. Run `npm test` and `npm run check` (svelte-check) in `app/`. Commit.

### Task 5: On-device check
- [ ] The owner runs `sudo packaging/linux/install.sh` (from the worktree) in a terminal tab. Then:
  - check that `siliconfanctl metrics` shows `gpu.load`, near 0 at idle and above 30 under 4× vkcube;
  - check that the GPU die temperature and GPU power show;
  - check that `/sys/kernel/tracing/instances/siliconfan-gpu` goes away after `systemctl stop siliconfand`.
- [ ] Screenshot of the app sidebar and charts. Fix whatever the real trace format breaks (via a RED test first).
