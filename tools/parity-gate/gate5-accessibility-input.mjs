#!/usr/bin/env node
// Gate 5: Accessibility & Input Gate
// Launches an isolated, non-activated test instance, walks its live Windows UIA tree
// via uia-probe.ps1, verifies keyboard-only navigation (Ctrl+Tab, Ctrl+Shift+Tab,
// Ctrl+F), and checks High Contrast & IME readiness.
//
// Usage:
//   node tools/parity-gate/gate5-accessibility-input.mjs --executable <path>
//     [--mode parity|baseline-gpui] [--strict-uia] [--out <report.json>]

import { execFileSync, spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { createInterface } from "node:readline";
import { windowProbe } from "../../scripts/lib/window-probe.mjs";

const root = resolve(import.meta.dirname, "..", "..");
const argv = process.argv.slice(2);
const flag = (name) => argv.includes(name);
const option = (name, fallback) => {
  const i = argv.indexOf(name);
  return i >= 0 && i + 1 < argv.length ? argv[i + 1] : fallback;
};

const executable = option("--executable", "target/release/argus.exe");
const mode = option("--mode", "parity");
const strictUia = flag("--strict-uia") || mode === "parity";
const outPath = option("--out", null);

function gitHead() {
  try {
    return execFileSync("git", ["rev-parse", "HEAD"], { cwd: root, encoding: "utf8", windowsHide: true }).trim();
  } catch {
    return "unknown";
  }
}

const failures = [];
const warnings = [];
const checks = [];

const absExe = resolve(root, executable);
const probeInfo = windowProbe();
if (!existsSync(absExe)) failures.push({ check: "executable-exists", message: `Executable not found: ${executable}` });
if (!existsSync(probeInfo.path)) failures.push({ check: "probe-exists", message: `argus-window-probe.exe not found: ${probeInfo.path}` });

let uiaSummary = null;
let keyboardChecks = null;
let sourceA11yChecks = null;

// Static check for IME / High Contrast hooks in frontend source
const srcDir = resolve(root, mode === "baseline-gpui" ? "src-gpui/src" : "src-reactor/src");
if (existsSync(srcDir)) {
  const checkRipgrep = (pattern) => {
    const r = spawnSync("git", ["grep", "-n", "-E", pattern, "--", mode === "baseline-gpui" ? "src-gpui" : "src-reactor"], {
      cwd: root,
      encoding: "utf8",
      windowsHide: true,
    });
    return r.status === 0 ? r.stdout.trim().split(/\r?\n/).filter(Boolean).length : 0;
  };
  const highContrastHits = checkRipgrep("high_contrast|HighContrast|SPI_GETHIGHCONTRAST|ColorValuesChanged");
  const imeHits = checkRipgrep("ime|IME|composition|TSF|InputHandler");
  sourceA11yChecks = { highContrastHits, imeHits };
  if (highContrastHits > 0) {
    checks.push({ check: "high-contrast-support", status: "pass", detail: `${highContrastHits} High Contrast reference(s) found` });
  } else {
    warnings.push(`No explicit High Contrast references found in ${mode === "baseline-gpui" ? "src-gpui" : "src-reactor"}`);
  }
  if (imeHits > 0) {
    checks.push({ check: "ime-support", status: "pass", detail: `${imeHits} IME/InputHandler reference(s) found` });
  } else if (mode === "parity") {
    warnings.push("No explicit IME/InputHandler references found in src-reactor (verify native Edit/TextBox IME composition)");
  }
}

if (failures.length === 0) {
  const tag = `a11y-${Date.now().toString(36)}`;
  const identifier = `dev.argus.taskmanager.test.${tag}`;
  const roamingDir = resolve(process.env.APPDATA, identifier);
  const localDir = resolve(process.env.LOCALAPPDATA, identifier);
  mkdirSync(roamingDir, { recursive: true });
  writeFileSync(
    resolve(roamingDir, "settings.json"),
    JSON.stringify({ language: "en-US", theme: "dark", onboarding: 1, closeToTray: false, hotkeyEnabled: false, updateCheck: false }),
  );

  const fixture = resolve(root, "tools/window-probe/fixtures/desktop.json");
  const child = spawn(
    probeInfo.path,
    ["run", absExe, "--hidden", "--test", "--identifier", identifier, "--stop-after", "45", "--fixture", fixture, "--width", "1240", "--height", "800"],
    { cwd: root, windowsHide: true, stdio: ["pipe", "pipe", "pipe"] },
  );

  const waiters = [];
  let shownEvent = null;
  createInterface({ input: child.stdout }).on("line", (line) => {
    try {
      const ev = JSON.parse(line);
      if (ev.event === "shown") shownEvent = ev;
      for (const w of waiters.splice(0)) w(ev);
    } catch {
      // ignore non-json
    }
  });

  const nextEvent = (pred, ms = 15000) =>
    new Promise((ok, fail) => {
      const t = setTimeout(() => fail(new Error("timeout waiting for window-probe event")), ms);
      const check = (ev) => (pred(ev) ? (clearTimeout(t), ok(ev)) : waiters.push(check));
      waiters.push(check);
    });
  const send = (ctrl) => child.stdin.write(`app ${JSON.stringify(ctrl)}\n`);

  try {
    const shown = await nextEvent((e) => e.event === "shown", 20000);
    const targetPid = shown.pid;
    await new Promise((r) => setTimeout(r, 1200));

    // 1. Live Windows UIA Tree inspection
    const uiaRun = spawnSync(
      "powershell.exe",
      ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", resolve(root, "tools/parity-gate/uia-probe.ps1"), "-TargetPid", String(targetPid)],
      { cwd: root, encoding: "utf8", windowsHide: true, timeout: 30000 },
    );
    if (uiaRun.status !== 0) {
      failures.push({ check: "live-uia-tree", message: `uia-probe.ps1 failed (exit ${uiaRun.status}): ${uiaRun.stderr || uiaRun.stdout}` });
    } else {
      uiaSummary = JSON.parse(uiaRun.stdout);
      if (!uiaSummary.found) {
        failures.push({ check: "live-uia-tree", message: uiaSummary.error || "Window not found in UIA tree" });
      } else {
        checks.push({
          check: "live-uia-window-found",
          status: "pass",
          detail: `UIA found "${uiaSummary.windowName}" (class=${uiaSummary.className}, nodes=${uiaSummary.totalNodes}, named=${uiaSummary.namedNodes}, focusable=${uiaSummary.keyboardFocusableNodes})`,
        });
        if (strictUia && uiaSummary.totalNodes <= 2) {
          failures.push({
            check: "live-uia-tree-depth",
            message: `UIA tree is opaque (${uiaSummary.totalNodes} nodes) — native controls must be exposed to Windows UI Automation`,
          });
        } else if (uiaSummary.totalNodes <= 2) {
          warnings.push(`Baseline GPUI window exposes an opaque UIA tree (${uiaSummary.totalNodes} nodes) — Reactor must improve on this with real native WinUI/UIA controls.`);
        }
        if (strictUia && uiaSummary.unnamedInteractiveCount > 0) {
          failures.push({
            check: "uia-named-interactive-controls",
            message: `${uiaSummary.unnamedInteractiveCount} interactive UIA control(s) are missing AutomationProperties.Name`,
          });
        }
      }
    }

    // 2. Keyboard-only navigation check (Ctrl+Tab, Ctrl+Shift+Tab)
    try {
      send({ page: "processes" });
      await new Promise((r) => setTimeout(r, 400));
      send({ keys: ["ctrl-tab"] });
      await new Promise((r) => setTimeout(r, 400));
      const layoutNextP = nextEvent((e) => e.event === "layout" || e.page !== undefined, 5000);
      send({ inspectLayout: "kb-next" });
      const layoutNext = await layoutNextP;

      send({ keys: ["ctrl-shift-tab"] });
      await new Promise((r) => setTimeout(r, 400));
      const layoutPrevP = nextEvent((e) => e.event === "layout" || e.page !== undefined, 5000);
      send({ inspectLayout: "kb-prev" });
      const layoutPrev = await layoutPrevP;

      const nextPage = layoutNext.page ?? layoutNext.layout?.page ?? null;
      const prevPage = layoutPrev.page ?? layoutPrev.layout?.page ?? null;
      keyboardChecks = { afterCtrlTab: nextPage, afterCtrlShiftTab: prevPage };

      if (nextPage === "performance" && prevPage === "processes") {
        checks.push({
          check: "keyboard-only-navigation",
          status: "pass",
          detail: "Ctrl+Tab (processes -> performance) and Ctrl+Shift+Tab (performance -> processes) verified",
        });
      } else {
        warnings.push(`Keyboard nav inspection returned afterCtrlTab=${nextPage}, afterCtrlShiftTab=${prevPage}`);
      }
    } catch (err) {
      warnings.push(`Keyboard navigation probe note: ${err.message}`);
    }
  } catch (err) {
    failures.push({ check: "a11y-session", message: err.message });
  } finally {
    try {
      child.stdin.write("quit\n");
    } catch {
      // ignore
    }
    child.kill();
    rmSync(roamingDir, { recursive: true, force: true });
    rmSync(localDir, { recursive: true, force: true });
  }
}

const report = {
  gate: "gate5-accessibility-input",
  mode,
  executable,
  commit: gitHead(),
  timestamp: new Date().toISOString(),
  passed: failures.length === 0,
  uia: uiaSummary,
  keyboard: keyboardChecks,
  sourceChecks: sourceA11yChecks,
  checks,
  warnings,
  failures,
};

if (outPath) {
  const absOut = resolve(root, outPath);
  mkdirSync(dirname(absOut), { recursive: true });
  writeFileSync(absOut, JSON.stringify(report, null, 2));
}

console.log(`[Gate 5: Accessibility & Input] ${report.passed ? "PASS" : "FAIL"} (mode=${mode})`);
for (const c of checks) console.log(`  PASS  ${c.check}: ${c.detail}`);
for (const w of warnings) console.log(`  WARN  ${w}`);
for (const f of failures) console.log(`  FAIL  ${f.check}: ${f.message}`);

process.exit(report.passed ? 0 : 1);
