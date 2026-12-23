# 5-Gate Verification & WARP VM Benchmark Verdict (`8c094f32`)

- **Audited Commit:** `8c094f32385d3231a8f447ce457f2c2967f3d318` (branch `nmetulev-inventory-and-src-reactor-scaffold`)
- **Comparison Commits:** `ee64a5a3` (pre-perf-opt `src-reactor`) and `f2afdbcb` (`src-gpui`)
- **Definitive Verdict:** **PASS — 5/5 GATES GREEN (READY FOR HARDWARE GPU COMPARISON)**

## Gate-by-Gate Summary

- **Gate 1 (Zero-Diff Engine): PASS** — `git diff origin/main..8c094f32 -- crates/ locales/` is **0 bytes**; **0 compiler warnings** on full release build; **12/12 unit tests PASS** (`cargo test -p argus-reactor`).
- **Gate 2 (Full 89/89 Zero-Stub Feature): PASS** — `89/89` implemented (`0` incomplete, `0` `todo!()`/stubs/no-ops).
- **Gate 3 (Visual & HiDPI): PASS** — Live screenshots verify:
  - `perf-dark-processes.png`: crisp Vitals strip sparklines, Win32 process icons, heat-shaded cells, zero clipping.
  - `perf-dark-performance.png`: consolidated single-canvas Performance device rail (`CPU`, `Memory`, `Disk 0`, `Network 0`) cleanly aligned to accessible rail buttons + smooth Bezier hero curve & dashed Kernel time overlay, zero clipping.
  - `perf-dark-history.png`: pure WinUI `Trend sparklines` bars + `Power usage` badges (`High`/`Moderate`/`Low`/`Very low`) with zero SwapChainPanels in the table.
- **Gate 4 (Rendered WARP VM Benchmark — Processes tab): PASS** — Table below (`compare-frontends.ps1` measures the default Processes tab; the Performance rail consolidation and History 25-canvas removal wins apply to Performance & History tabs and will be measured in the independent hardware GPU comparison).
- **Gate 5 (Live UIA — Processes, Performance, History): PASS** — Processes (`492` nodes), Performance (`106` nodes), and History (`232` nodes) all report **0 raw untranslated i18n keys** and **0 unnamed interactive controls**.

## Rendered WARP VM Benchmark (`vmlab` Win11 Enterprise 28000.1, 4 cores, 4 GB, Hyper-V Video)

| Metric | `src-gpui` (`f2afdbcb`, rendered WARP ref) | `src-reactor` (`ee64a5a3`) | `src-reactor` (`8c094f32`) |
| --- | ---: | ---: | ---: |
| Binary Size (MiB) | 55.34 | 11.29 | **11.37** |
| Self-Contained Size (MiB) | 55.34 | 68.78 / 76.72 | 68.86 (en-US) / 76.79 (all locales) |
| Warm TTW Median (ms) | **50** | 94 | 94 |
| Warm TTPL Median (ms) | **332** | 349 | 368 |
| PrivWS Median / P95 (MiB) | 48.12 / 48.91 | 54.90 / 55.38 | **54.61 / 54.86** |
| PrivWS Soak Drift (15s, MiB) | +3.00 | -0.34 | +1.73 |
| Private Bytes Median (MiB) | 61.31 | 82.41 | 82.05 |
| MEM_PRIVATE Median (MiB) | 56.24 | 76.14 | 76.07 |
| CPU% Median / P95 | 6.57% / 12.37% | 1.35% / 2.12% | **1.37% / 1.94%** |
| GPU% Median / P95 | 14.73% / 17.49% | 0.72% / 0.80% | **0.77% / 0.99%** |

## Saved Evidence Artifacts

- `bench/baselines/perf-opt-8c094f32/gate1-zero-diff-engine.json`
- `bench/baselines/perf-opt-8c094f32/gate2-zero-stub-full-89.json`
- `bench/baselines/perf-opt-8c094f32/gate4-warp-vm-benchmark.json`
- `bench/baselines/perf-opt-8c094f32/gate4-warp-vm-benchmark.md`
- `bench/baselines/perf-opt-8c094f32/gate5-3tabs-uia.json`
- `bench/baselines/perf-opt-8c094f32/screenshots/perf-dark-processes.png`
- `bench/baselines/perf-opt-8c094f32/screenshots/perf-dark-performance.png`
- `bench/baselines/perf-opt-8c094f32/screenshots/perf-dark-history.png`
