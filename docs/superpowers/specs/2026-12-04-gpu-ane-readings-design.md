# GPU and Neural Engine readings (Linux) — short design

Status: waiting for the owner's approval. The approach was chosen 2026-12-04 ("Usage + temp (A)").

## Intent
The owner asked, before the Mac version: "lets get the GPU stats working and also need graph like readings like the CPU for both GPU and ANE". Today the GPU row says "not on Linux yet". The Neural Engine row shows its load, but a stray "run Identify sensors" tag sits next to it. Both should read like the CPU clusters: a live number, a small bar graph in the sidebar, and a chart.

## What Linux gives (measured on the j493, 2026-12-04)
- **GPU temperature: SMC keys Tg0e, Tg0f, Tg0m, Tg0n, Tg0q, Tg0r.** Under GPU load (4× vkcube, 2 W) they rose about 10 °C. Under a heavier CPU load (8 busy threads, 10 W) they rose about 4 °C. The earlier note that "no GPU key rose" came from a load too light to count.
- **GPU power: SMC PP1b** (already named "GPU power"). About 2 W under load, 0 W near idle.
- **GPU usage: kernel GPU-scheduler tracing.** The `gpu_scheduler` events `drm_sched_job_run` and `drm_sched_job_done` exist, and the root daemon can read them. Usage is the share of time with at least one GPU job between run and done.
- **GPU clock: measured, but too costly to keep.** In a test boot on 2026-12-04, `asahi.debug_flags=0x40000` made the driver log the firmware's stats: PowerState with a pstate index (it mapped to opp-table-gpu: 444 to 1398 MHz; pstate 0 means off), Utilization, AvgPower and TempSensor. That came to about 1,000 kernel-log lines a second, even at idle (21,467 lines in the first ~35 s). That's too much for the journal and the disk. The option was removed. GPU clock on Linux would need a driver change to expose pstate without logging; that's out of scope.
- **Not available:** per-app GPU usage (asahi has no fdinfo stats), the Neural Engine clock (no operating points, and the firmware handles it), and Neural Engine power on Linux so far. The Mac session is identifying the SMC key using Apple's powermetrics.
- **Shared ids with macOS:** `gpu.load` (role `load.gpu`) and `gpu.freq` (role `clock.gpu`).

## Goals
1. **Daemon, GPU usage.** A new `backend-linux/src/gpu.rs` produces metric `gpu.load` (Percent, role `load.gpu`).
   - It uses a private trace instance, `/sys/kernel/tracing/instances/siliconfan-gpu`, with only the two events enabled. Global tracing is never touched.
   - Each tick it reads the instance's buffer without blocking, matches run and done events by fence, and turns the union of busy intervals into %.
   - On daemon start it removes any stale instance it finds. On exit it removes its own.
   - If tracefs or the events are missing, there's no metric, and the app says why.
2. **SMC names.** Tg0e/f/m/n/q/r become "GPU die 1…6" for t8112 only, in `crates/core/src/smc_keys.rs`, with the load test as the comment. `gpu.die.max` then appears through the existing derive step.
3. **Sidebar, GPU row.**
   - Header: "GPU · G14G" on the left, usage % on the right.
   - Line: "10-core · 47 °C · 2.1 W".
   - A bar strip of the last 30 s of usage, one bar per 1-second sample, in the same style and height as the CPU core bars.
4. **Sidebar, Neural Engine row.** The same layout: load % on the right, the line "16-core · 15.8 TOPS · N jobs/s", and the 30 s bar strip. The "run Identify sensors" tag goes; ANE power isn't measurable, so it isn't shown.
5. **Charts.**
   - A new "GPU" panel (percent): usage, filled.
   - The Temperature panel's existing "GPU die" line starts working.
   - The Power panel's "GPU" line already exists and gets its data from PP1b.
   - The Neural Engine panel stays.
   - The Clocks panel keeps its GPU line (`clock.gpu`), hidden when there's no data rather than shown as "not on Linux yet". macOS reports the GPU clock through IOReport, so the Mac version needs the line. On Linux it stays hidden (see the clock finding above).

Sketch of the sidebar:
```
GPU · G14G                         38 %
10-core · 47 °C · 2.1 W
▁▁▂▅▇█▇▆▅▃▂▁▁▁▂▃▅▆▇▇▆▅▃▂▁▁▁▁▁▁   (last 30 s)
Neural Engine                       0 %
16-core · 15.8 TOPS · 0 jobs/s
▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁
```

## Found on the device (2026-12-05)
The GPU die sensors sometimes read ~4.6 °C while the GPU is power-gated. A reading below 10 °C from those keys means "asleep": the reader reports that sensor's last awake value, or nothing if it has none yet. Dropping the reading instead would make the gpu fan curve see a lost input and go to max fan whenever the GPU idles.

## Behaviour change to note
The fan config already has a "gpu" curve on `gpu.die.max`. It has had no input on Linux until now. Once the Tg keys are named, the fans will also respond to GPU heat. That's intended: it's what the curve was for.

## Non-goals
macOS (its own session). GPU clock. Per-app GPU use. Any writes to the GPU or the SMC.

## Approaches
- **Chosen (A): usage from scheduler tracing, plus SMC temperature and power.** It reads only. It costs one small trace record per GPU job. Jobs waiting in the firmware queue count as busy, so the figure may read high under heavy load.
- (B) Temperature and power only. No tracing, but no usage bar. The owner picked A.
- eBPF: rejected. It's a big dependency and gives the same data as A.

## Calls made by Claude
- The 30 s bar strip uses the store's existing history; it isn't a new buffer.
- The mock data (`app/src/lib/mock.ts`) gets `gpu.load` so the dev view shows it.
- Fence matching, and the exact event field format, are checked on the device first. The format files are root-only, so this needs a one-time read-only sudo listing.
