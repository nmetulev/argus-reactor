# Milestone 2 Adversarial Parity Audit Verdict (`fa5cdea8`)

- **Audited Commit:** `fa5cdea8422a9e69cdfd77bcec2f4a4e76745903` (branch `nmetulev-inventory-and-src-reactor-scaffold`)
- **Upstream Baseline Commit:** `f2afdbcb0b262d40128b010530a6764fed8759ea` (`src-gpui`)
- **Audit Scope:** Gates 1–5 at `--milestone 2` (43/89 items implemented = **48.3%**, 1 partial, 45 pending)
- **Overall Milestone 2 Verdict:** **FAIL — BLOCKED FROM ADVANCING TO MILESTONE 3**

## Gate-by-Gate Summary

| Gate | Scope | Verdict | Key Evidence |
| --- | --- | --- | --- |
| **Gate 1: Zero-Diff Engine** | `crates/`, `locales/`, `src-reactor` | **PASS** | 0 unauthorized changes under `crates/` or `locales/`. Directly depends on `argus-core`, `argus-app`, `argus-view-logic`, `argus-service`. 81 engine crate references, 216 i18n calls, 0 mock/bypass patterns. All 9 unit tests pass (`all_78_process_column_labels_resolve_in_locales`, `all_src_reactor_i18n_keys_resolve_in_all_locales`, `regional_provider_formats_numbers`, etc.). |
| **Gate 2: Zero-Stub Feature** | `--milestone 2` / Full (89 items) | **PASS (M2, with hygiene notes)** / **FAIL (Full)** | 43/43 M1+M2 items implemented; 0 `todo!()`/`unimplemented!()`/no-op handlers. Full parity: **46/89 remaining** (M3–M5). Full virtualized `ItemsRepeater` (`VirtualSource::new`) removes the M1 `.take(80)` cap. Real `argus-core`/`argus-app` actions wired for End, End Tree, Priority, Suspend/Resume, Efficiency Mode, Dump, Debug, Window Control, Run Task, Restart Explorer, Inspector, Reveal, Clipboard, CSV Export. |
| **Gate 3: Visual, HiDPI & Smoothness** | Live WinUI 3 Dark & Light screenshots | **FAIL (BLOCKER — 3 visual defects)** | (1) **Treemap tile text bleeds unclipped across adjacent tiles** into an unreadable overlapping mess in both Dark & Light themes (`m2-dark-processes-treemap.png`, `m2-light-processes-treemap.png`); (2) **Vitals strip sparklines draw directly through KPI headline/subtitle text** (e.g., Disk `"321.5 MB/s"`, Memory `"2.50 GB / 3.87 GB"`); (3) **Details pane empty-state tip hard-clips mid-letter** at the right edge (`"Select it again to c"`). |
| **Gate 4: Reproducible Benchmark** | WARP VM (`vmlab` Win11, 4c/4GB) | **FAIL (invalid hidden-window run)** | `compare-frontends.ps1` passed `--hidden --test`, which caused `src-reactor` to keep its window hidden (`warmTtwMedianMs = 0`, `PrivWS = 8.94 MiB`) while the visible live UI screenshot shows `argus-reactor.exe` using **`53.2 MB`** Private WS. `gate4-benchmark.mjs` has been hardened to fail fast if `warmTtwMedianMs <= 0`. Bare exe size is `9.37 MiB`; full self-contained runtime is `66.87 MiB` (en-US) / `74.80 MiB` (all locales) vs `55.34 MiB` for GPUI. |
| **Gate 5: Accessibility & Input** | Live Windows UIA + Keyboard | **PASS** | `446` UIA nodes (`434` named, `71` focusable, **0 unnamed interactive controls**, **0 raw untranslated i18n keys**). All 9 native `ControlType.TabItem` controls expose `SelectionItemPattern`. Live `SendKeys` verified `Ctrl+Tab`, `Ctrl+Shift+Tab`, `Ctrl+2`, `Ctrl+1`, and `Ctrl+F` (focuses Search `Edit`). `SPI_GETHIGHCONTRAST` wired. |

## Blocking Issues Required Before Advancing to Milestone 3

1. **Clip and trim Treemap tile labels inside each tile rect (`src-reactor/src/charts.rs:306-320`, Gate 3 BLOCKER):**
   - `draw_treemap_panel` calls `ctx.draw_text(&tile.label, tile_fmt, ...)` with `WordWrapping::NoWrap` and no clip rect or text trimming, causing Direct2D to paint strings far past `rx + rw` across neighboring tiles (visible in `m2-dark-processes-treemap.png` and `m2-light-processes-treemap.png`).
   - Clip every tile's text drawing to `(rx + 4, ry + 2, rw - 8, rh - 4)` (e.g., via `ctx.push_axis_aligned_clip(...)` + `pop_axis_aligned_clip()`, or `TextTrimming::CharacterEllipsis` / `TextLayout` with `max_width`), and skip drawing text on tiles too small to legibly fit it.
2. **Separate Vitals strip sparklines from KPI text (`src-reactor/src/charts.rs:140-185`, Gate 3 BLOCKER):**
   - Currently the sparkline plot band (`plot_top = h * 0.48` to `h - 4`, i.e., `y = 32..64`) overlaps the headline (`y = 20..40`) and subtitle (`y = 42..58`), drawing a literal strike-through line across Disk `"321.5 MB/s"` and Memory `"2.50 GB / 3.87 GB"` in both Dark and Light themes.
   - Either place the sparkline in a dedicated right-hand region of each card (e.g., left 55% KPI text, right 45% sparkline) or draw a subtle translucent background sparkline with a soft area fill behind the bottom band so it never strikes through text.
3. **Wrap Details pane empty-state tip text (`src-reactor/src/processes_ui.rs:943-947`, Gate 3 BLOCKER):**
   - Add `.text_wrapping(TextWrapping::Wrap)` to the `details.overview.selectTip` and `snap.hardware.cpu.name` `TextBlock`s in `build_details_pane` so text never hard-clips mid-letter at the right edge of the Details pane.
4. **Ensure `--hidden --test` creates a discoverable HWND (`src-reactor/src/cli.rs` / `main.rs`, Gate 4 BLOCKER):**
   - When launched with `--hidden --test`, `src-reactor` must still create its top-level `WinUIDesktopWin32WindowClass` HWND so the benchmark harness (`FindMainWindowForPid` + `ShowBottomNoActivate`) can place it at `HWND_BOTTOM` and measure real **rendered** UI memory (`PrivWS` / `Private Bytes` / `MEM_PRIVATE`), `CPU%`, `GPU%`, and `Warm TTW` honestly (never measuring an unrendered hidden process).

## Non-Blocking Code Hygiene Notes (Fix During M2 Polish or M3)

- `ActiveDialog::Confirm` in `dialogs.rs` / `main.rs` has no `DialogClosed` primary-button arm (currently unused/dead code).
- `ActiveDialog::Priority` opens with hardcoded `Priority::Normal` defaults instead of pre-populating the selected process's current priority, and ignores errors on `set_io_priority` / `set_memory_priority` / `set_cpu_sets`.
- `Move {} up` / `Move {} down` automation names in `dialogs.rs:554-565` are hardcoded English rather than localized.

## Saved Evidence Artifacts

- `bench/baselines/milestone-2-audit/gate1-zero-diff-engine.json`
- `bench/baselines/milestone-2-audit/gate2-zero-stub-m2.json`
- `bench/baselines/milestone-2-audit/gate2-zero-stub-full.json`
- `bench/baselines/milestone-2-audit/gate4-warp-vm-benchmark.json`
- `bench/baselines/milestone-2-audit/gate4-warp-vm-benchmark.md`
- `bench/baselines/milestone-2-audit/gate5-uia.json`
- `bench/baselines/milestone-2-audit/gate5-live-checks.json`
- `bench/baselines/milestone-2-audit/screenshots/m2-dark-processes-table.png`
- `bench/baselines/milestone-2-audit/screenshots/m2-dark-processes-details.png`
- `bench/baselines/milestone-2-audit/screenshots/m2-dark-processes-treemap.png`
- `bench/baselines/milestone-2-audit/screenshots/m2-light-processes-treemap.png`
- `bench/baselines/milestone-2-audit/screenshots/m2-light-processes-table.png`
