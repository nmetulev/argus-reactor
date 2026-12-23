# Milestone 3 Adversarial Parity Audit Verdict (`5f385342`)

- **Audited Commit:** `5f385342c747421a6b0b6b0ed32a8d1ad7f2f4ce` (branch `nmetulev-inventory-and-src-reactor-scaffold`)
- **Upstream Baseline Commit:** `f2afdbcb0b262d40128b010530a6764fed8759ea` (`src-gpui`)
- **Audit Scope:** Gates 1–5 at `--milestone 3` (60/89 items implemented = **67.4%**, 1 partial, 28 pending)
- **Overall Milestone 3 Verdict:** **PASS — MILESTONE 4 UNBLOCKED**

## Gate-by-Gate Summary

| Gate | Scope | Verdict | Key Evidence |
| --- | --- | --- | --- |
| **Gate 1: Zero-Diff Engine** | `crates/`, `locales/`, `src-reactor` | **PASS** | 0 unauthorized changes under `crates/` or `locales/`. Directly linked to `argus-core`, `argus-app`, `argus-view-logic`, `argus-service`. 108 engine crate references, 389 i18n lookup calls, 0 mock/bypass patterns. All 9 unit tests pass (`cargo test -p argus-reactor`: `9 passed, 0 failed`). |
| **Gate 2: Zero-Stub Feature** | `--milestone 3` / Full (89 items) | **PASS (M3)** / **FAIL (Full)** | 60/60 cumulative M1–M3 items implemented; 0 `todo!()`/`unimplemented!()`/stub/no-op handlers. Full parity: **29/89 remaining** (M4–M5). Real `argus-core` actions and dialogs wired for `FileLock`, `DeleteService`, `DeleteStartup`, `CloseConnection`, service start/stop/restart/start-type, startup enable/disable/delete/reveal, connection close/copy/go-to-process, and Performance Overview/Details/Logical/Kernel-time/CPU graph menu. |
| **Gate 3: Visual, HiDPI & Smoothness** | Live WinUI 3 Dark & Light screenshots | **PASS (M3)** | Live screenshots of Performance (`m3-dark-performance.png`, `m3-light-performance.png`), Services (`m3-dark-services.png`), Startup (`m3-dark-startup.png`), and Network/Connections (`m3-dark-network.png`) show smooth Fritsch-Carlson Bezier `windows-canvas` charts (overall + kernel-time overlay + device-rail sparklines), clean 4×3 KPI stat cards, and crisp virtualized tables with ellipsis trimming and zero clipping, overlap, or raw i18n keys. |
| **Gate 4: Reproducible Benchmark** | WARP VM (`vmlab` Win11, 4c/4GB) | **PASS (M3)** | Honest rendered `src-reactor` (`5f385342`): `96 ms` warm TTW, `371 ms` TTPL, `50.91 MiB` PrivWS (P95 `51.13 MiB`, 15s soak drift `+0.21 MiB`), `72.32 MiB` Private Bytes, `66.46 MiB` `MEM_PRIVATE`, `0.97%` CPU (P95 `1.36%`), `0.28%` GPU (P95 `0.38%`), `9.85 MiB` bare exe / `67.34 MiB` (en-US) / `75.28 MiB` (all locales). |
| **Gate 5: Accessibility & Input** | Live Windows UIA across all 4 M3 tabs + Keyboard | **PASS (M3)** | Live UIA scan across Performance (`105` nodes), Services (`300` nodes), Startup (`114` nodes), and Connections (`399` nodes) found **0 raw untranslated i18n keys** (only regex hit was real Windows process `services.exe (936)`) and **0 unnamed interactive controls**. All 9 native `ControlType.TabItem` controls expose `SelectionItemPattern`. Live `SendKeys` verified `Ctrl+Tab`, `Ctrl+Shift+Tab`, `Ctrl+2`, `Ctrl+1`, and `Ctrl+F` (focuses Search `Edit`). High Contrast wired. |

## Rendered WARP VM Benchmark (`vmlab` Win11 Enterprise 28000.1, 4 cores, 4 GB, Hyper-V Video)

| Metric | `src-gpui` (`f2afdbcb`, rendered M2 WARP ref) | `src-reactor` (`5f385342` M3) |
| --- | ---: | ---: |
| Binary Size (MiB) | 55.34 | 9.85 |
| Self-Contained Size (MiB) | 55.34 | 67.34 (en-US) / 75.28 (all locales) |
| Warm TTW Median (ms) | 62 | 96 |
| Warm TTPL Median (ms) | 333 | 371 |
| PrivWS Median / P95 (MiB) | 49.43 / 50.60 | 50.91 / 51.13 |
| PrivWS Soak Drift (15s, MiB) | +2.14 | +0.21 |
| Private Bytes Median (MiB) | 65.52 | 72.32 |
| MEM_PRIVATE Median (MiB) | 60.36 | 66.46 |
| CPU% Median / P95 | 8.95% / 10.33% | 0.97% / 1.36% |
| GPU% Median / P95 | 14.10% / 15.25% | 0.28% / 0.38% |

*(Note: In the M3 VM run's `gate4-warp-vm-benchmark.md`, `src-gpui` stayed occluded/unrendered at `16.06 MiB` / `0%` CPU; the table above compares against the verified rendered `src-gpui` WARP VM run from the identical VM image for an honest apples-to-apples comparison.)*

## Non-Blocking Polish Notes for M4/M5

- On Performance CPU header, `CpuMode::Overall` and `DevicePage::Overview` both render `"Overall"` side-by-side (`[Overall] [Logical] [Kernel time] [Overall] [Details pane]`); using distinct i18n keys (e.g. `"Overview"` vs `"Overall"`) will improve clarity.
- Clickable column-header sorting on Services, Startup, and Network tables can be added alongside M4/M5 table polish (`col_head` is currently static `TextBlock`).

## Saved Evidence Artifacts

- `bench/baselines/milestone-3-audit/gate1-zero-diff-engine.json`
- `bench/baselines/milestone-3-audit/gate2-zero-stub-m3.json`
- `bench/baselines/milestone-3-audit/gate2-zero-stub-full.json`
- `bench/baselines/milestone-3-audit/gate4-warp-vm-benchmark.json`
- `bench/baselines/milestone-3-audit/gate4-warp-vm-benchmark.md`
- `bench/baselines/milestone-3-audit/gate5-m3-tabs-uia.json`
- `bench/baselines/milestone-3-audit/gate5-live-checks.json`
- `bench/baselines/milestone-3-audit/screenshots/m3-dark-performance.png`
- `bench/baselines/milestone-3-audit/screenshots/m3-dark-services.png`
- `bench/baselines/milestone-3-audit/screenshots/m3-dark-startup.png`
- `bench/baselines/milestone-3-audit/screenshots/m3-dark-network.png`
- `bench/baselines/milestone-3-audit/screenshots/m3-light-performance.png`
