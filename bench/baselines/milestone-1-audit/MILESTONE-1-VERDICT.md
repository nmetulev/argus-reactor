# Milestone 1 Adversarial Parity Audit Verdict (`460970fa`)

- **Audited Commit:** `460970fa8dbaa2292c08505a7fe8665ae65b9a8d` (branch `nmetulev-inventory-and-src-reactor-scaffold`)
- **Upstream Baseline Commit:** `f2afdbcb0b262d40128b010530a6764fed8759ea` (`src-gpui`)
- **Audit Scope:** `--milestone 1` (11/89 items in `parity-manifest.json`) + full parity progress (11/89 implemented = **12.4%**, 3 partial, 75 pending)
- **Overall Milestone 1 Verdict:** **FAIL — BLOCKED FROM ADVANCING TO MILESTONE 2**

## Gate-by-Gate Summary

| Gate | Scope | Verdict | Key Evidence |
| --- | --- | --- | --- |
| **Gate 1: Zero-Diff Engine** | `crates/`, `locales/`, `src-reactor` | **PASS** | 0 unauthorized changes under `crates/` or `locales/`. Directly depends on `argus-core`, `argus-app`, `argus-view-logic`, `argus-service`. 0 mock/bypass patterns; live `SamplerBridge` delivers real `argus_core::Snapshot` (108 real processes in VM). |
| **Gate 2: Zero-Stub Feature** | `--milestone 1` / Full (89 items) | **PASS (M1)** / **FAIL (Full)** | 11/11 M1 items marked implemented; 0 `todo!()`/`unimplemented!()`/no-op callbacks. Full parity: **78/89 incomplete** (3 partial, 75 pending). Smell-test note: 6 tabs render `"Scheduled for Milestone N"` cards; Processes caps at `.take(80)`. |
| **Gate 3: Visual, HiDPI & Smoothness** | Live WinUI 3 screenshots + `ui-shots` | **FAIL (BLOCKER)** | **10+ raw untranslated i18n keys rendered literally in live UI**; **column header text clipping & overlap** on Processes; missing `--hidden`/`--test`/`--identifier`/`window-probe` protocol so automated non-activating WGC capture fails on host. |
| **Gate 4: Reproducible Benchmark** | WARP VM (`vmlab` Win11, 4c/4GB) | **PASS (with size/packaging notes)** | Steady-state WARP VM CPU `0.58%` (vs GPUI `7.53%`), GPU `0.15%` (vs `14.91%`), PrivWS `40.24 MiB` (vs `46.95 MiB`), soak drift `-0.15 MiB`. Warm TTW slower (`126 ms` vs `47 ms`). Full self-contained size is `73.91 MiB` (`8.48 MiB` exe + WinAppSDK DLLs/PRI/assets) vs `55.34 MiB` for GPUI. |
| **Gate 5: Accessibility & Input** | Live Windows UIA + Keyboard | **FAIL (BLOCKER)** | Strong native UIA tree (`531` nodes, `526` named, **0 unnamed interactive controls**, 11 patterns), **but** Search `Edit` exposes raw key `"shell.search.placeholder"`, keyboard shortcuts (`Ctrl+Tab`, `Ctrl+Shift+Tab`, `Ctrl+1..9`, `Ctrl+F`) are not wired, High Contrast is not wired, and tabs use `ControlType.Button` instead of `ControlType.TabItem`. |

## Blocking Issues Required Before Advancing to Milestone 2

1. **Fix all broken i18n keys & add a full-key verification test (Gate 3 & Gate 5 BLOCKER):**
   - Live screenshots and UIA dump prove these keys do not exist in `locales/en-US/*.json` and render literally as raw dot-separated strings:
     - `shell.search.placeholder` (TitleBar Search `TextBox` + UIA Name)
     - `processes.column.name`, `processes.column.pid`, `processes.column.cpu`, `processes.column.mem`, `processes.column.threads`, `processes.column.handles`
     - `performance.devices.cpu`, `performance.devices.memory`, `performance.devices.disk`, `performance.devices.network`, `performance.devices.gpu`
   - Expand `--smoke-test` / unit tests to assert **every** `i18n::t(...)` call in `src-reactor/src/` resolves to a real localized string (not equal to the key).
2. **Fix Processes table column header clipping/overlap (Gate 3 BLOCKER):**
   - In `m1-reactor-dark-processes.png`, right-aligned headers overflow and collide horizontally (`esses.column.pidicesses.column.cpuprocesses.column.mem...`). Add `TextTrimming::CharacterEllipsis` / proper column widths and verify with screenshots.
3. **Wire keyboard-only navigation & tab UIA semantics (Gate 5 BLOCKER):**
   - Wire `Ctrl+Tab`, `Ctrl+Shift+Tab`, `Ctrl+1`..`Ctrl+9`, and `Ctrl+F` (focus search box) in `src-reactor/src/main.rs`.
   - Use proper tab semantics (`TabItem` / `SelectionItemPattern`) so screen readers announce tabs as tabs rather than generic buttons.
4. **Implement non-activating test-harness flags (`--hidden`, `--test`, `--identifier`) (Gate 3 BLOCKER):**
   - `src-reactor` currently ignores `--hidden`, `--test`, and `--identifier`, causing host test runs to pop a foreground window and preventing automated Gate 3 (`ui-shots.mjs`) / Gate 5 runs on the host without `vmlab`.
5. **Document & verify self-contained WinAppSDK packaging (Gate 4 NOTE):**
   - Running `argus-reactor.exe` without the `Microsoft.UI.Xaml/` and locale `.mui` subdirectories crashes immediately with `0xC000027B` (`0x80073B01` `ERROR_MRM_MAP_NOT_FOUND`). Always report both bare exe (`8.48 MiB`) and full self-contained bundle (`65.97 MiB` en-US / `73.91 MiB` all locales) when comparing against `argus.exe` (`55.34 MiB`).

## WARP VM Side-by-Side Benchmark (`vmlab` Win11 Enterprise 28000.1, 4 cores, 4 GB, Hyper-V Video)

| Metric | `src-gpui` (`f2afdbcb`) | `src-reactor` (`460970fa` M1) |
| --- | ---: | ---: |
| Binary Size (MiB) | 55.34 | 8.48 |
| Self-Contained Size (MiB) | 55.34 | 65.97 (en-US) / 73.91 (all locales) |
| Warm TTW Median (ms) | 47 | 126 |
| Warm TTPL Median (ms) | 318 | 382 |
| PrivWS Median / P95 (MiB) | 46.95 / 47.39 | 40.24 / 40.48 |
| PrivWS Soak Drift (15s, MiB) | +1.89 | -0.15 |
| Private Bytes Median (MiB) | 61.23 | 63.08 |
| MEM_PRIVATE Median (MiB) | 55.66 | 57.26 |
| CPU% Median / P95 | 7.53% / 11.78% | 0.58% / 0.97% |
| GPU% Median / P95 | 14.91% / 19.99% | 0.15% / 0.23% |

## Saved Evidence Artifacts

- `bench/baselines/milestone-1-audit/gate1-zero-diff-engine.json`
- `bench/baselines/milestone-1-audit/gate2-zero-stub-m1.json`
- `bench/baselines/milestone-1-audit/gate2-zero-stub-full.json`
- `bench/baselines/milestone-1-audit/gate4-warp-vm-benchmark.json`
- `bench/baselines/milestone-1-audit/gate4-warp-vm-benchmark.md`
- `bench/baselines/milestone-1-audit/gate5-reactor-uia.json`
- `bench/baselines/milestone-1-audit/screenshots/m1-reactor-dark-processes.png`
- `bench/baselines/milestone-1-audit/screenshots/m1-reactor-dark-performance.png`
- `bench/baselines/milestone-1-audit/screenshots/m1-reactor-light-performance.png`
- `bench/baselines/milestone-1-audit/screenshots/m1-reactor-light-services.png`
