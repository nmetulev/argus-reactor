# Argus Reactor (`src-reactor`)

`src-reactor` is a native **WinUI 3 + Rust** frontend for [Argus](README.md) built on [`windows-reactor`](https://github.com/microsoft/windows-rs), [`windows-canvas`](https://github.com/microsoft/windows-rs), and [`windows-text`](https://github.com/microsoft/windows-rs), replacing only `src-gpui/` while preserving 100% of Argus's Rust telemetry, view-logic, privileged service, and localization layers.

## Architecture & Zero-Cheating Contract

- **Unmodified Shared Core**: `crates/argus-core`, `crates/argus-app`, `crates/argus-view-logic`, `crates/argus-service`, `crates/argus-update-signature`, and all 14 `locales/` catalogs remain **100% untouched** (`git diff origin/main -- crates/ locales/` is strictly 0 bytes).
- **Zero Mocked Collectors**: Every live metric, process row, service, startup item, network connection, persisted history series, and system action flows directly through `argus_app::sampler::Sampler`, `argus_core`, `argus_view_logic`, and `argus_service`.
- **Native WinUI 3 + Direct2D/DirectWrite**:
  - Full 9-tab navigation (`Processes`, `Performance`, `Services`, `Startup`, `Connections`, `History`, `Components`, `Settings`, `About`), 78 process columns with draggable resize grips, virtualized `ItemsRepeater` tables, 31 dialogs, native context menus, keyboard shortcuts, and Win32 system tray / quick-panel / desktop & taskbar monitors.
  - Hardware-accelerated sliding-window Bezier charts rendered via consolidated `windows-canvas` surfaces (at most 1–2 `SwapChainPanel`s per tab: 1 shared Vitals strip on Processes, 1 shared device-rail sparkline canvas + 1 hero chart on Performance, 1 hero chart on History).
  - Full parity inventory tracked in [`PARITY-CHECKLIST.md`](PARITY-CHECKLIST.md) and [`parity-manifest.json`](parity-manifest.json) (89/89 items implemented).

## Building & Running `src-reactor`

Prerequisites: Windows 10/11 (x64 or ARM64), MSVC Rust toolchain (`stable-x86_64-pc-windows-msvc` / `rustc 1.100+`). Self-contained Windows App SDK runtime DLLs are staged automatically next to the executable by `src-reactor/build.rs`.

```powershell
# Run unit tests (including the 14-locale source-scanning i18n check)
cargo test -p argus-reactor

# Build optimized release binary
cargo build --release -p argus-reactor

# Run non-interactive smoke test (i18n, theme tokens, live argus-app snapshot)
.\target\release\argus-reactor.exe --smoke-test

# Launch Argus Reactor
.\target\release\argus-reactor.exe
```

Test-harness CLI flags (matching `src-gpui`):
- `--test --identifier <id>` — isolated instance identifier, non-activating bottom placement
- `--hidden` — headless background mode (`--hidden --test` renders a hidden discoverable HWND for benchmarks)
- `--page <processes|performance|services|startup|network|history|components|settings|about>` — open directly on a specific tab
- `--stop-after <ms>` — exit cleanly after `<ms>` milliseconds

## Running the 5-Gate Adversarial Parity & Benchmark Suite

This repository includes an automated 5-gate Zero-Stub Feature & Performance Gate (`tools/parity-gate/`) and a side-by-side benchmark harness (`bench/compare-frontends.ps1`) comparing `src-reactor` against same-repo `src-gpui`:

```powershell
# Run the 5-gate adversarial audit (Core Immutability, Zero-Stub, Visual/Layout, Perf Benchmark, UIA/i18n Accessibility)
node tools/parity-gate/run-all.mjs

# Run head-to-head release comparison (src-reactor vs src-gpui: TTW, TTPL, PrivWS, CPU%, GPU%, curve fluidity)
pwsh -File bench/compare-frontends.ps1
```
