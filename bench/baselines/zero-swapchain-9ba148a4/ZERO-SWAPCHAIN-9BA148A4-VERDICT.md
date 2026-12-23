# 5-Gate Verification & WARP VM Benchmark Verdict (`9ba148a4`)

- **Audited Commit:** `9ba148a462262c489d678111fa814695ce44b140` (branch `nmetulev-inventory-and-src-reactor-scaffold`, zero-`SwapChainPanel` tiled-bitmap + DirectComposition `Translation.X` glide + push-on-snapshot wake)
- **Comparison Commits:** `f000f929` (prior `SwapChainPanel` `src-reactor`) and `f2afdbcb` (`src-gpui`)
- **Definitive Verdict:** **PASS (with Gate 4 WARP VM Regression Flag vs `f000f929` — Ready for Independent Hardware GPU Comparison)**

## Gate-by-Gate Summary

- **Gate 1 (Zero-Diff Engine): PASS** — `git diff origin/main..9ba148a4 -- crates/ locales/` is **0 bytes** AND `git diff f2afdbcb..9ba148a4 -- crates/ locales/` is **0 bytes**; **0 compiler warnings** on full release build; **13/13 unit tests PASS** (including `tiled_curve_enforces_512px_tile_limit_and_draws_pixels`).
- **Gate 2 (Full 89/89 Zero-Stub Feature): PASS** — `89/89` implemented (`0` incomplete, `0` `todo!()`/stubs/no-ops).
- **Gate 3 (Visual & HiDPI): PASS** — Live screenshots verify:
  - `zsc-dark-processes.png`: crisp 1 Hz HiDPI tiled Bezier Vitals sparklines (CPU, Memory, Disk, Network), Win32 process icons, heat-shaded cells, zero clipping/overlap.
  - `zsc-dark-performance.png`: crisp tiled Bezier hero curve with vertical gradient fill, dashed Kernel-time overlay, clean right-edge continuity, and aligned device-rail sparklines, zero clipping.
  - `zsc-dark-history.png`: crisp tiled CPU curve + pure-WinUI Trend sparklines + Power usage badges, zero clipping. *(Minor visual note: with <5 min of history samples, the History curve ends ~2/3 across the plot rather than flush-right.)*
- **Gate 5 (Live UIA — Processes, Performance, History): PASS** — Processes (`584` nodes), Performance (`123` nodes), and History (`240` nodes) all report **0 raw untranslated i18n keys** and **0 unnamed interactive controls**.
- **Gate 4 (Rendered WARP VM Benchmark): PASS vs `src-gpui`, REGRESSION FLAG vs `f000f929`**
  - `Warm TTW` improved (`110 ms -> 94 ms`) and 15s soak drift stayed low (`+0.42 MiB`).
  - However, in WARP software rendering on Processes, `9ba148a4` regressed vs `f000f929`: `CPU%` `1.16% -> 3.48%` (**3.0×**), `GPU%` `0.62% -> 5.92%` (**9.5×**), `PrivWS` `49.65 -> 55.57 MiB` (`+5.92 MiB`), `Private Bytes` `70.63 -> 78.51 MiB` (`+7.88 MiB`). Likely caused by 4 independent ~24 Hz `GlideStrip` `SetTranslation` timers + 1 Hz WIC/XAML bitmap uploads hitting WARP software composition harder than 1 shared `SwapChainPanel`. Verify whether hardware GPU DComp eliminates this overhead in the independent hardware GPU comparison.

## Rendered WARP VM Benchmark (`vmlab` Win11 Enterprise 28000.1, 4 cores, 4 GB, Hyper-V Video)

| Metric | `src-gpui` (`f2afdbcb`, rendered WARP ref) | `src-reactor` (`f000f929`) | `src-reactor` (`9ba148a4`) |
| --- | ---: | ---: | ---: |
| Binary Size (MiB) | 55.34 | 11.37 | 11.41 |
| Self-Contained Size (MiB) | 55.34 | 68.86 / 76.80 | 68.91 (en-US) / 76.84 (all locales) |
| Warm TTW Median (ms) | **50** | 110 | **94** |
| Warm TTPL Median (ms) | **332** | 367 | 367 |
| PrivWS Median / P95 (MiB) | 48.12 / 48.91 | **49.65 / 49.84** | 55.57 / 55.95 |
| PrivWS Soak Drift (15s, MiB) | +3.00 | **+0.39** | +0.42 |
| Private Bytes Median (MiB) | 61.31 | **70.63** | 78.51 |
| MEM_PRIVATE Median (MiB) | 56.24 | **64.70** | 72.58 |
| CPU% Median / P95 | 6.57% / 12.37% | **1.16% / 1.54%** | 3.48% / 5.03% |
| GPU% Median / P95 | 14.73% / 17.49% | **0.62% / 1.55%** | 5.92% / 6.27% |

## Saved Evidence Artifacts

- `bench/baselines/zero-swapchain-9ba148a4/gate1-zero-diff-engine.json`
- `bench/baselines/zero-swapchain-9ba148a4/gate2-zero-stub-full-89.json`
- `bench/baselines/zero-swapchain-9ba148a4/gate4-warp-vm-benchmark.json`
- `bench/baselines/zero-swapchain-9ba148a4/gate4-warp-vm-benchmark.md`
- `bench/baselines/zero-swapchain-9ba148a4/gate5-3tabs-uia.json`
- `bench/baselines/zero-swapchain-9ba148a4/screenshots/zsc-dark-processes.png`
- `bench/baselines/zero-swapchain-9ba148a4/screenshots/zsc-dark-performance.png`
- `bench/baselines/zero-swapchain-9ba148a4/screenshots/zsc-dark-history.png`
