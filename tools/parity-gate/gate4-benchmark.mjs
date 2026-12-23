#!/usr/bin/env node
// Gate 4 wrapper: Reproducible Same-Repo Benchmark Gate
// Invokes bench/compare-frontends.ps1 and validates regression / soak thresholds.
//
// Usage:
//   node tools/parity-gate/gate4-benchmark.mjs --gpui <exe> [--reactor <exe>]
//     [--soak-seconds 15] [--warp-vm] [--max-soak-drift-mib 25] [--out <report.json>]

import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..", "..");
const argv = process.argv.slice(2);
const flag = (name) => argv.includes(name);
const option = (name, fallback) => {
  const i = argv.indexOf(name);
  return i >= 0 && i + 1 < argv.length ? argv[i + 1] : fallback;
};

const gpuiExe = option("--gpui", "target/release/argus.exe");
const reactorExe = option("--reactor", "");
const soakSeconds = Number(option("--soak-seconds", "15"));
const maxSoakDriftMiB = Number(option("--max-soak-drift-mib", "25"));
const warpVm = flag("--warp-vm");
const outPath = option("--out", "target/parity-gate/gate4-benchmark.json");
const outMd = option("--out-md", "target/parity-gate/gate4-benchmark.md");

const psArgs = [
  "-NoProfile",
  "-ExecutionPolicy",
  "Bypass",
  "-File",
  resolve(root, "bench/compare-frontends.ps1"),
  "-GpuiExe",
  resolve(root, gpuiExe),
  "-SoakSeconds",
  String(soakSeconds),
  "-OutJson",
  resolve(root, outPath),
  "-OutMarkdown",
  resolve(root, outMd),
];
if (reactorExe) psArgs.push("-ReactorExe", resolve(root, reactorExe));
if (warpVm) psArgs.push("-WarpVm");

const run = spawnSync("powershell.exe", psArgs, {
  cwd: root,
  encoding: "utf8",
  windowsHide: true,
  timeout: (soakSeconds * 4 + 300) * 1000,
});

if (run.stdout) process.stdout.write(run.stdout);
if (run.stderr) process.stderr.write(run.stderr);

const failures = [];
if (run.status !== 0) {
  failures.push({ check: "benchmark-runner", message: `compare-frontends.ps1 exited with code ${run.status}` });
} else if (existsSync(resolve(root, outPath))) {
  const data = JSON.parse(readFileSync(resolve(root, outPath), "utf8").replace(/^\uFEFF/, ""));
  for (const key of ["gpui", "reactor"]) {
    const m = data.hardware?.[key];
    if (!m) continue;
    if (m.samples === 0) {
      failures.push({ check: `${key}-samples`, message: `${key} produced 0 soak samples (process exited prematurely)` });
    }
    if (m.warmTtwMedianMs <= 0) {
      failures.push({
        check: `${key}-window-visible`,
        message: `${key} reported warmTtwMedianMs=${m.warmTtwMedianMs} (main window was never found/shown — hidden-process benchmark is invalid)`,
      });
    }
    if (m.privWsDriftMiB > maxSoakDriftMiB) {
      failures.push({
        check: `${key}-soak-drift`,
        message: `${key} PrivWS grew by +${m.privWsDriftMiB} MiB during ${soakSeconds}s soak (limit: ${maxSoakDriftMiB} MiB)`,
      });
    }
  }
  data.passed = failures.length === 0;
  data.failures = failures;
  mkdirSync(dirname(resolve(root, outPath)), { recursive: true });
  writeFileSync(resolve(root, outPath), JSON.stringify(data, null, 2));
}

console.log(`[Gate 4: Reproducible Benchmark] ${failures.length === 0 ? "PASS" : "FAIL"}`);
for (const f of failures) console.log(`  FAIL  ${f.check}: ${f.message}`);
process.exit(failures.length === 0 ? 0 : 1);
