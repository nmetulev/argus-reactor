#!/usr/bin/env node
// Master Orchestrator: Unforgiving Community Parity Gate
// Runs all 5 adversarial gates against src-gpui (baseline) or src-reactor (parity)
// built from the exact same commit. Exits non-zero if ANY enabled gate fails.
//
// Usage:
//   # Upstream GPUI baseline capture:
//   node tools/parity-gate/run-all.mjs --mode baseline-gpui --gpui target/release/argus.exe --out-dir bench/baselines/gpui-upstream
//
//   # Milestone parity gate (src-reactor vs src-gpui at same commit):
//   node tools/parity-gate/run-all.mjs --mode parity --gpui target/release/argus.exe --reactor target/release/argus-reactor.exe --compare bench/baselines/gpui-upstream/screenshots

import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..", "..");
const argv = process.argv.slice(2);
const flag = (name) => argv.includes(name);
const option = (name, fallback) => {
  const i = argv.indexOf(name);
  return i >= 0 && i + 1 < argv.length ? argv[i + 1] : fallback;
};

const mode = option("--mode", "parity"); // "parity" | "baseline-gpui"
const baseRef = option("--base", "main");
const gpuiExe = option("--gpui", "target/release/argus.exe");
const reactorExe = option("--reactor", "");
const outDirRel = option("--out-dir", mode === "baseline-gpui" ? "bench/baselines/gpui-upstream" : "target/parity-gate/latest");
const compareDir = option("--compare", "");
const milestoneCap = option("--milestone", "");
const soakSeconds = option("--soak-seconds", "15");
const language = option("--language", "en-US");
const warpVm = flag("--warp-vm");
const liveVisual = flag("--live-visual");
const selectedGates = new Set(option("--gates", "1,2,3,4,5").split(",").map((s) => s.trim()));

const outDir = resolve(root, outDirRel);
mkdirSync(outDir, { recursive: true });

const commit = execFileSync("git", ["rev-parse", "HEAD"], { cwd: root, encoding: "utf8", windowsHide: true }).trim();
const targetExe = mode === "baseline-gpui" ? gpuiExe : (reactorExe || gpuiExe);

const results = [];

function runGate(id, name, scriptRel, args) {
  if (!selectedGates.has(String(id))) return;
  console.log(`\n=== Running Gate ${id}: ${name} ===`);
  const started = Date.now();
  const r = spawnSync(process.execPath, [resolve(root, scriptRel), ...args], {
    cwd: root,
    stdio: "inherit",
    windowsHide: true,
  });
  const durationMs = Date.now() - started;
  results.push({
    gate: id,
    name,
    passed: r.status === 0,
    exitCode: r.status ?? 1,
    durationMs,
  });
}

// Gate 1: Zero-Diff Engine
runGate(1, "Zero-Diff Engine", "tools/parity-gate/gate1-zero-diff-engine.mjs", [
  "--base",
  baseRef,
  "--mode",
  mode,
  "--out",
  join(outDir, "gate1-zero-diff-engine.json"),
]);

// Gate 2: Zero-Stub Feature
const gate2Args = [
  "--mode",
  mode,
  "--target-dir",
  mode === "baseline-gpui" ? "src-gpui" : "src-reactor",
  "--out",
  join(outDir, "gate2-zero-stub-feature.json"),
];
if (milestoneCap) gate2Args.push("--milestone", milestoneCap);
runGate(2, "Zero-Stub Feature", "tools/parity-gate/gate2-zero-stub-feature.mjs", gate2Args);

// Gate 3: Visual, HiDPI & Smoothness
const gate3Args = [
  "--label",
  mode === "baseline-gpui" ? "gpui-baseline-visual" : "reactor-parity-visual",
  "--executable",
  targetExe,
  "--language",
  language,
  "--save-dir",
  join(outDir, "screenshots"),
  "--out",
  join(outDir, "gate3-visual-smoothness.json"),
];
if (compareDir) gate3Args.push("--compare", compareDir);
if (liveVisual) gate3Args.push("--live");
runGate(3, "Visual, HiDPI & Smoothness", "tools/parity-gate/gate3-visual-smoothness.mjs", gate3Args);

// Gate 4: Reproducible Same-Repo Benchmark
const gate4Args = [
  "--gpui",
  gpuiExe,
  "--soak-seconds",
  soakSeconds,
  "--out",
  join(outDir, "gate4-benchmark.json"),
  "--out-md",
  join(outDir, "gate4-benchmark.md"),
];
if (reactorExe) gate4Args.push("--reactor", reactorExe);
if (warpVm) gate4Args.push("--warp-vm");
runGate(4, "Reproducible Same-Repo Benchmark", "tools/parity-gate/gate4-benchmark.mjs", gate4Args);

// Gate 5: Accessibility & Input
runGate(5, "Accessibility & Input", "tools/parity-gate/gate5-accessibility-input.mjs", [
  "--mode",
  mode,
  "--executable",
  targetExe,
  "--out",
  join(outDir, "gate5-accessibility-input.json"),
]);

const allPassed = results.every((r) => r.passed);
const summary = {
  mode,
  commit,
  timestamp: new Date().toISOString(),
  allPassed,
  results,
};

writeFileSync(join(outDir, "parity-gate-summary.json"), JSON.stringify(summary, null, 2));

const mdLines = [
  `# Argus Parity Gate Report (${mode})`,
  "",
  `- **Commit:** \`${commit}\``,
  `- **Timestamp:** ${summary.timestamp}`,
  `- **Overall Result:** **${allPassed ? "PASS" : "FAIL"}**`,
  "",
  "| Gate | Name | Result | Duration |",
  "| --- | --- | --- | ---: |",
  ...results.map((r) => `| Gate ${r.gate} | ${r.name} | ${r.passed ? "PASS" : "FAIL"} | ${(r.durationMs / 1000).toFixed(1)}s |`),
  "",
];
writeFileSync(join(outDir, "parity-gate-summary.md"), mdLines.join("\n"));

console.log(`\n=== PARITY GATE SUMMARY (${mode}): ${allPassed ? "ALL PASS" : "FAILED"} ===`);
for (const r of results) {
  console.log(`  Gate ${r.gate} (${r.name}): ${r.passed ? "PASS" : "FAIL"} (${(r.durationMs / 1000).toFixed(1)}s)`);
}

process.exit(allPassed ? 0 : 1);
