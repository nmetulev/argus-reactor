# Argus Unforgiving Community Parity Gate

Independent adversarial QA suite (Workstream 2) designed to run at every milestone against **both** `src-gpui` and `src-reactor` built from the **exact same commit**.

## Separation of Duties

- This directory (`tools/parity-gate/`) and `bench/` contain only independent verification, probing, and benchmark tooling.
- Gate scripts never modify `src-reactor/`, `crates/`, or `locales/`.
- Every interactive test window is launched with an isolated identifier (`dev.argus.taskmanager.test.<tag>`), hidden/bottom-placed (`HWND_BOTTOM | SWP_NOACTIVATE`), and captured via `Windows.Graphics.Capture` so it never steals desktop focus.

## The 5 Strict Gates

| Gate | Script | What It Enforces |
| --- | --- | --- |
| **Gate 1: Zero-Diff Engine** | `node tools/parity-gate/gate1-zero-diff-engine.mjs` | Fails if `crates/` or `locales/` has unauthorized changes vs `--base`, or if `src-reactor` mocks/bypasses `argus-core`, `argus-app`, `argus-view-logic`, or `locales/` (`tr!`). |
| **Gate 2: Zero-Stub Feature** | `node tools/parity-gate/gate2-zero-stub-feature.mjs` | Audits `parity-manifest.json` / `PARITY-CHECKLIST.md`, fails on any `todo!()`, `unimplemented!()`, `TODO`/`STUB`/`PLACEHOLDER`, no-op event handlers, or missing `Page::ALL` (9 tabs) handlers. |
| **Gate 3: Visual, HiDPI & Smoothness** | `node tools/parity-gate/gate3-visual-smoothness.mjs` | Captures all 9 tabs in Dark & Light themes (18 screenshots), runs Argus's text/layout/blank-capture audit, captures a 2s WGC Performance curve fluidity recording, and computes pixel diffs against the baseline. |
| **Gate 4: Reproducible Benchmark** | `pwsh -File bench/compare-frontends.ps1` / `node tools/parity-gate/gate4-benchmark.mjs` | Measures binary & self-contained size, warm TTW & TTPL, `PrivWS`, `Private Bytes`, `MEM_PRIVATE` (`VirtualQueryEx`), `CPU%`, `GPU%` (PDH GPU Engine), soak drift, and optional `vmlab` WARP VM benchmarks. |
| **Gate 5: Accessibility & Input** | `node tools/parity-gate/gate5-accessibility-input.mjs` + `uia-probe.ps1` | Walks the live Windows UIA tree (without stealing focus), checks unnamed interactive controls, verifies keyboard-only navigation (`Ctrl+Tab` / `Ctrl+Shift+Tab`), High Contrast, and IME hooks. |

## Quick Commands

### Run All 5 Gates (Upstream GPUI Baseline)

```powershell
node tools/parity-gate/run-all.mjs `
  --mode baseline-gpui `
  --gpui target/release/argus.exe `
  --out-dir bench/baselines/gpui-upstream
```

### Run All 5 Gates (Milestone Parity Check: `src-reactor` vs `src-gpui`)

```powershell
node tools/parity-gate/run-all.mjs `
  --mode parity `
  --gpui target/release/argus.exe `
  --reactor target/release/argus-reactor.exe `
  --compare bench/baselines/gpui-upstream/screenshots `
  --soak-seconds 60 `
  --warp-vm
```

### Run Individual Gates

```powershell
# Gate 1
node tools/parity-gate/gate1-zero-diff-engine.mjs --base main --mode parity

# Gate 2
node tools/parity-gate/gate2-zero-stub-feature.mjs --mode parity --target-dir src-reactor

# Gate 3
node tools/parity-gate/gate3-visual-smoothness.mjs --label milestone-1 --executable target/release/argus-reactor.exe --compare bench/baselines/gpui-upstream/screenshots

# Gate 4 (Hardware GPU + 60s Soak + vmlab WARP VM)
powershell -ExecutionPolicy Bypass -File bench/compare-frontends.ps1 -GpuiExe target/release/argus.exe -ReactorExe target/release/argus-reactor.exe -SoakSeconds 60 -WarpVm

# Gate 5
node tools/parity-gate/gate5-accessibility-input.mjs --mode parity --executable target/release/argus-reactor.exe --strict-uia
```
