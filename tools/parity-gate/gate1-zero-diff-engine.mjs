#!/usr/bin/env node
// Gate 1: Zero-Diff Engine Gate
// Fails if `crates/` or `locales/` has unauthorized changes relative to `--base`,
// or if `src-reactor/` mocks, forks, or bypasses argus-core / argus-app / argus-view-logic / argus-service.
//
// Usage:
//   node tools/parity-gate/gate1-zero-diff-engine.mjs [--base main] [--mode parity|baseline-gpui]
//     [--allow-engine-diff <path-to-justification.md>] [--out <report.json>]

import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";

const argv = process.argv.slice(2);
const option = (name, fallback) => {
  const i = argv.indexOf(name);
  return i >= 0 && i + 1 < argv.length ? argv[i + 1] : fallback;
};

const defaultRoot = resolve(import.meta.dirname, "..", "..");
const root = resolve(option("--repo-root", defaultRoot));

const baseRef = option("--base", "main");
const mode = option("--mode", "parity"); // "parity" | "baseline-gpui"
const allowDiffFile = option("--allow-engine-diff", null);
const outPath = option("--out", null);

const PROTECTED_PREFIXES = ["crates/", "locales/"];
const REQUIRED_ENGINE_CRATES = ["argus-core", "argus-app", "argus-view-logic"];
const FORBIDDEN_CRATE_DEPS = ["sysinfo", "wmi", "heim", "battery", "nvml-wrapper"];

const FORBIDDEN_PATTERNS = [
  {
    id: "mock-collector",
    regex: /\b(MockCollector|FakeCollector|DummyCollector|StubCollector|mock_processes|fake_snapshot|dummy_snapshot|stub_snapshot)\b/,
    reason: "Mock/fake/stub collector or snapshot bypasses argus-core",
  },
  {
    id: "hardcoded-process-list",
    regex: /\b(FAKE_PROCESSES|MOCK_PROCESSES|SAMPLE_PROCESSES|DUMMY_PROCESSES)\b/,
    reason: "Hardcoded process list bypasses real argus-core collection",
  },
  {
    id: "direct-sysinfo-import",
    regex: /\buse\s+(sysinfo|wmi)::/,
    reason: "Direct sysinfo/wmi usage bypasses argus-core NT native engine",
  },
];

function git(args) {
  return execFileSync("git", args, {
    cwd: root,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
    windowsHide: true,
  }).trim();
}

function walkRsFiles(dir, out = []) {
  if (!existsSync(dir)) return out;
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) {
      if (entry.name === "target" || entry.name === "tests") continue;
      walkRsFiles(full, out);
    } else if (entry.isFile() && entry.name.endsWith(".rs")) {
      out.push(full);
    }
  }
  return out;
}

function stripTestModules(source) {
  // Strip trailing #[cfg(test)] mod tests { ... } blocks to avoid false positives in unit tests.
  const idx = source.search(/#\[cfg\(test\)\]/);
  return idx >= 0 ? source.slice(0, idx) : source;
}

const failures = [];
const warnings = [];
const checks = [];

const headSha = git(["rev-parse", "HEAD"]);
let baseSha = null;
try {
  baseSha = git(["rev-parse", baseRef]);
} catch {
  warnings.push(`Base ref '${baseRef}' not found locally; checking working tree only.`);
}

// 1. Check git diff against base + working tree for protected paths
const changedProtected = new Set();
if (baseSha) {
  const diffCommitted = git(["diff", "--name-only", `${baseSha}...HEAD`, "--", ...PROTECTED_PREFIXES]);
  for (const line of diffCommitted.split(/\r?\n/).filter(Boolean)) changedProtected.add(line);
}
const diffWorktree = git(["status", "--porcelain", "--", ...PROTECTED_PREFIXES]);
for (const line of diffWorktree.split(/\r?\n/).filter(Boolean)) {
  const file = line.slice(3).trim();
  if (file) changedProtected.add(file);
}

if (changedProtected.size > 0) {
  const allowed = allowDiffFile && existsSync(resolve(root, allowDiffFile));
  if (!allowed) {
    failures.push({
      check: "zero-diff-protected-paths",
      message: `Unauthorized modifications under crates/ or locales/ (${changedProtected.size} file(s))`,
      files: [...changedProtected].sort(),
    });
  } else {
    warnings.push(
      `Engine diff override active (${allowDiffFile}) for ${changedProtected.size} file(s): ${[...changedProtected].join(", ")}`,
    );
  }
} else {
  checks.push({
    check: "zero-diff-protected-paths",
    status: "pass",
    detail: `0 unauthorized changes under ${PROTECTED_PREFIXES.join(", ")} relative to ${baseRef}`,
  });
}

// 2. Check frontend Cargo.toml & source integrity
const targetCrateDir = mode === "baseline-gpui" ? resolve(root, "src-gpui") : resolve(root, "src-reactor");
const targetCargoToml = join(targetCrateDir, "Cargo.toml");

if (!existsSync(targetCargoToml)) {
  failures.push({
    check: "frontend-crate-present",
    message: `Expected frontend crate manifest not found: ${relative(root, targetCargoToml)}`,
  });
} else {
  const manifest = readFileSync(targetCargoToml, "utf8");
  const missingDeps = REQUIRED_ENGINE_CRATES.filter((crate) => !new RegExp(`^\\s*${crate}\\s*=`, "m").test(manifest));
  if (missingDeps.length > 0) {
    failures.push({
      check: "engine-crate-dependencies",
      message: `${relative(root, targetCargoToml)} is missing required workspace engine crates: ${missingDeps.join(", ")}`,
    });
  } else {
    checks.push({
      check: "engine-crate-dependencies",
      status: "pass",
      detail: `${relative(root, targetCargoToml)} depends on ${REQUIRED_ENGINE_CRATES.join(", ")}`,
    });
  }

  const badDeps = FORBIDDEN_CRATE_DEPS.filter((dep) => new RegExp(`^\\s*${dep}\\s*=`, "m").test(manifest));
  if (badDeps.length > 0) {
    failures.push({
      check: "no-alternative-collection-crates",
      message: `${relative(root, targetCargoToml)} pulls forbidden alternative telemetry crates: ${badDeps.join(", ")}`,
    });
  } else {
    checks.push({
      check: "no-alternative-collection-crates",
      status: "pass",
      detail: "No forbidden alternative telemetry crates in Cargo.toml",
    });
  }

  // Scan production Rust sources for mock/bypass patterns
  const rsFiles = walkRsFiles(join(targetCrateDir, "src"));
  const bypassHits = [];
  let trMacroUses = 0;
  let argusCoreUses = 0;

  for (const file of rsFiles) {
    const raw = readFileSync(file, "utf8");
    const prod = stripTestModules(raw);
    const lines = prod.split(/\r?\n/);
    for (let i = 0; i < lines.length; i++) {
      const line = lines[i];
      if (/\btr!\s*\(/.test(line) || /\btheme::label\b/.test(line) || /\bi18n::(t|text|page_title)\s*\(/.test(line)) trMacroUses++;
      if (/\bargus_(core|app|view_logic|service)\b/.test(line)) argusCoreUses++;
      for (const pat of FORBIDDEN_PATTERNS) {
        if (pat.regex.test(line)) {
          bypassHits.push({
            file: relative(root, file).replace(/\\/g, "/"),
            line: i + 1,
            rule: pat.id,
            reason: pat.reason,
            snippet: line.trim().slice(0, 140),
          });
        }
      }
    }
  }

  if (bypassHits.length > 0) {
    failures.push({
      check: "no-engine-mocks-or-bypass",
      message: `Found ${bypassHits.length} engine mock/bypass violation(s) in ${relative(root, targetCrateDir)}`,
      hits: bypassHits,
    });
  } else {
    checks.push({
      check: "no-engine-mocks-or-bypass",
      status: "pass",
      detail: `Scanned ${rsFiles.length} Rust source files: 0 engine mock/bypass patterns`,
    });
  }

  if (argusCoreUses === 0) {
    failures.push({
      check: "active-engine-usage",
      message: `${relative(root, targetCrateDir)} does not reference argus_core / argus_app / argus_view_logic in src/`,
    });
  } else {
    checks.push({
      check: "active-engine-usage",
      status: "pass",
      detail: `${argusCoreUses} engine crate references and ${trMacroUses} i18n lookup calls across ${rsFiles.length} files`,
    });
  }

  if (trMacroUses === 0) {
    failures.push({
      check: "i18n-locales-usage",
      message: `${relative(root, targetCrateDir)} has 0 calls to tr!() / theme::label — likely hardcoding UI strings instead of using locales/`,
    });
  }
}

const report = {
  gate: "gate1-zero-diff-engine",
  mode,
  commit: headSha,
  baseRef,
  baseSha,
  timestamp: new Date().toISOString(),
  passed: failures.length === 0,
  checks,
  warnings,
  failures,
};

if (outPath) {
  const absOut = resolve(root, outPath);
  mkdirSync(dirname(absOut), { recursive: true });
  writeFileSync(absOut, JSON.stringify(report, null, 2));
}

console.log(`[Gate 1: Zero-Diff Engine] ${report.passed ? "PASS" : "FAIL"} (mode=${mode}, commit=${headSha.slice(0, 8)})`);
for (const c of checks) console.log(`  PASS  ${c.check}: ${c.detail}`);
for (const w of warnings) console.log(`  WARN  ${w}`);
for (const f of failures) {
  console.log(`  FAIL  ${f.check}: ${f.message}`);
  if (f.files) for (const file of f.files) console.log(`        - ${file}`);
  if (f.hits) for (const h of f.hits.slice(0, 20)) console.log(`        - ${h.file}:${h.line} [${h.rule}] ${h.snippet}`);
}

process.exit(report.passed ? 0 : 1);
