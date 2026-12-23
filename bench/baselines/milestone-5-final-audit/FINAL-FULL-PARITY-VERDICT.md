# Final 100% Full-Parity Adversarial Audit Verdict (`93d1b91b`)

- **Audited Commit:** `93d1b91b6549fba910f7a026ac5807a4fb4bb6d7` (branch `nmetulev-inventory-and-src-reactor-scaffold`)
- **Upstream Baseline Commit:** `f2afdbcb0b262d40128b010530a6764fed8759ea` (`src-gpui`)
- **Audit Scope:** Full 89/89 parity (NO `--milestone` filter) across Gates 1–5
- **Overall Final Full-Parity Verdict:** **FAIL — 5 M5 HOST/MONITOR SMELL-TEST BLOCKERS MUST BE WIRED**

## Gate-by-Gate Summary (Full 89/89 Parity)

| Gate | Scope | Verdict | Key Evidence |
| --- | --- | --- | --- |
| **Gate 1: Zero-Diff Engine** | `crates/`, `locales/`, `src-reactor` | **PASS** | `git diff origin/main..93d1b91b -- crates/ locales/` is **0 bytes**. 120 engine crate references, 603 i18n lookup calls across 23 files, 0 mock/bypass patterns. All 11 unit tests pass (`cargo test -p argus-reactor`: `11 passed, 0 failed`). |
| **Gate 2: Zero-Stub Feature (Full 89/89)** | Manifest + Adversarial Code Audit | **FAIL (BLOCKER — 5 M5 dead-code/no-op defects)** | Automated manifest check passed `89/89` (`0` incomplete, `0` `todo!()`), **but** adversarial code inspection of Milestone 5 caught 5 unwired/no-op host & monitor behaviors (detailed below) plus 1 `rustc` dead-code warning (`SingleInstanceGuard::already_running` never read). |
| **Gate 3: Visual, HiDPI & Smoothness** | All 9 tabs Dark & Light screenshots | **PASS** | All 9 tabs (Processes, Performance, Services, Startup, Connections, History, Components, Settings, About) verified visually across Dark & Light themes with zero clipping, zero overlap, zero raw i18n keys, and smooth `windows-canvas` charts. |
| **Gate 4: Reproducible Benchmark** | Honest rendered WARP VM (`vmlab` Win11, 4c/4GB) | **PASS** | `src-reactor` (`93d1b91b`): `94 ms` warm TTW, `359 ms` TTPL, `50.67 MiB` PrivWS (P95 `50.92 MiB`, 15s soak drift `+0.57 MiB`), `72.29 MiB` Private Bytes, `66.41 MiB` `MEM_PRIVATE`, `0.77%` CPU (P95 `1.16%`), `0.26%` GPU (P95 `0.32%`), `10.62 MiB` bare exe / `68.11 MiB` (en-US) / `76.05 MiB` (all locales). |
| **Gate 5: Accessibility & Input (All 9 Tabs)** | Live Windows UIA across all 9 tabs + Keyboard | **PASS** | Live UIA scan across **all 9 tabs** (`Processes` 453 / `Performance` 107 / `Services` 302 / `Startup` 116 / `Connections` 401 / `History` 193 / `Components` 77 / `Settings` 105 / `About` 77 nodes) found **0 raw untranslated i18n keys** and **0 unnamed interactive controls**. 9/9 native `ControlType.TabItem` controls expose `SelectionItemPattern`. Live `Ctrl+Tab`/`Ctrl+Shift+Tab`/`Ctrl+1..2`/`Ctrl+F` verified. High Contrast wired. |

## The 5 Milestone 5 Smell-Test Blockers (Must Fix Before 100% Parity Sign-Off)

1. **`SingleInstanceGuard::already_running` is never enforced (`src-reactor/src/host_lifecycle.rs:27` & `main.rs`):**
   - `rustc` itself warns `warning: field already_running is never read`.
   - When `already_running` is `true` (outside `--test`), the second instance must activate/bring-to-front the existing Argus window (e.g., via `FindWindowW` + `ShowWindow`/`SetForegroundWindow`) and exit cleanly instead of spawning a duplicate instance.
2. **`GlobalHotkey` thread never pumps `WM_HOTKEY` (`src-reactor/src/host_lifecycle.rs:82-89`):**
   - `GlobalHotkey::set_enabled(true)` calls `RegisterHotKey(None, 1, MOD_CONTROL | MOD_SHIFT, 'A')` and then sleeps in a loop (`thread::sleep(200ms)`) without ever calling `PeekMessageW` / `GetMessageW`, so pressing the global hotkey does literally nothing.
   - Pump messages with `PeekMessageW` (or `MsgWaitForMultipleObjects`), and on `WM_HOTKEY` restore/activate or hide the main Argus window.
3. **System Tray `tray_wndproc` ignores `WM_TRAY_CALLBACK` (`src-reactor/src/shell_monitors.rs:285-305`):**
   - `NOTIFYICONDATAW` registers `uCallbackMessage: WM_TRAY_CALLBACK`, but `tray_wndproc` only handles `WM_CLOSE` and `WM_DESTROY`. Left-clicking or right-clicking the tray icon does nothing.
   - Handle `WM_TRAY_CALLBACK`: on `WM_LBUTTONUP` / `WM_LBUTTONDBLCLK` restore/focus the main window; on `WM_RBUTTONUP` show a real Win32 `TrackPopupMenu` context menu (Open Argus, Hide/Show Monitors, Quit).
4. **`verify_pq_update_signature` is `#[allow(dead_code)]` with empty `&[]` pubkeys (`src-reactor/src/host_lifecycle.rs:150-163`):**
   - Passing `&[]` to `argus_update_signature::verify` means it can never verify a real signature, and `ActiveDialog::Update` never calls it or reads `resources/app.json`'s `updater.pqPubkeys`.
   - Load `updater.pqPubkeys` from `include_str!("../../resources/app.json")` (read-only, never modifying `resources/app.json`), wire `verify_pq_update_signature` with those real pubkeys, and display real signature-verifier readiness / status in `ActiveDialog::Update` (no `#[allow(dead_code)]`).
5. **Quick-Panel & live overlay monitor property updates are state-only (`src-reactor/src/main.rs:1710-1735`):**
   - `ToggleQuickPanel` only toggles a boolean without showing/hiding an actual quick-panel UI or window.
   - `AdjustDeskOpacity`, `ToggleDeskFlag` (`topmost`, `click_through`), and `SetTaskbarOffset` mutate state fields without applying the new opacity/ex-style/position to an already-open overlay HWND. Apply live updates via `SetLayeredWindowAttributes` / `SetWindowPos` / `SetWindowLongPtrW` when the monitor HWND is active, and render a real Quick-Panel card/overlay when `quick_panel_open` is true.

## Final Rendered WARP VM Side-by-Side Benchmark (`vmlab` Win11 Enterprise 28000.1, 4 cores, 4 GB, Hyper-V Video)

| Metric | `src-gpui` (`f2afdbcb`, rendered WARP ref) | `src-reactor` (`93d1b91b` M5) |
| --- | ---: | ---: |
| Binary Size (MiB) | 55.34 | 10.62 |
| Self-Contained Size (MiB) | 55.34 | 68.11 (en-US) / 76.05 (all locales) |
| Warm TTW Median (ms) | 62 | 94 |
| Warm TTPL Median (ms) | 333 | 359 |
| PrivWS Median / P95 (MiB) | 49.43 / 50.60 | 50.67 / 50.92 |
| PrivWS Soak Drift (15s, MiB) | +2.14 | +0.57 |
| Private Bytes Median (MiB) | 65.52 | 72.29 |
| MEM_PRIVATE Median (MiB) | 60.36 | 66.41 |
| CPU% Median / P95 | 8.95% / 10.33% | 0.77% / 1.16% |
| GPU% Median / P95 | 14.10% / 15.25% | 0.26% / 0.32% |

## Saved Evidence Artifacts

- `bench/baselines/milestone-5-final-audit/gate1-zero-diff-engine.json`
- `bench/baselines/milestone-5-final-audit/gate2-zero-stub-full-89.json`
- `bench/baselines/milestone-5-final-audit/gate4-warp-vm-benchmark.json`
- `bench/baselines/milestone-5-final-audit/gate4-warp-vm-benchmark.md`
- `bench/baselines/milestone-5-final-audit/gate5-all9-tabs-uia.json`
- `bench/baselines/milestone-5-final-audit/gate5-live-checks.json`
- `bench/baselines/milestone-5-final-audit/screenshots/m5-dark-components.png`
- `bench/baselines/milestone-5-final-audit/screenshots/m5-light-components.png`
