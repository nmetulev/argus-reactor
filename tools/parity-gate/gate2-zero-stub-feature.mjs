#!/usr/bin/env node
// Gate 2: Zero-Stub Feature Gate
// Audits every item on PARITY-CHECKLIST.md / parity-manifest.json and scans
// frontend sources for todo!(), unimplemented!(), placeholder/stub comments,
// decorative no-op event handlers, and missing Page::ALL tab handlers.
//
// Usage:
//   node tools/parity-gate/gate2-zero-stub-feature.mjs [--mode parity|baseline-gpui]
//     [--manifest parity-manifest.json] [--checklist PARITY-CHECKLIST.md]
//     [--target-dir src-reactor] [--out <report.json>]

import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";

const argv = process.argv.slice(2);
const option = (name, fallback) => {
  const i = argv.indexOf(name);
  return i >= 0 && i + 1 < argv.length ? argv[i + 1] : fallback;
};

const defaultRoot = resolve(import.meta.dirname, "..", "..");
const root = resolve(option("--repo-root", defaultRoot));
const mode = option("--mode", "parity"); // "parity" | "baseline-gpui"
const manifestPath = option("--manifest", "parity-manifest.json");
const checklistPath = option("--checklist", "PARITY-CHECKLIST.md");
const targetDirRel = option("--target-dir", mode === "baseline-gpui" ? "src-gpui" : "src-reactor");
const rawMilestone = option("--milestone", null);
const milestoneCap = rawMilestone ? (/^\d+$/.test(rawMilestone) ? `M${rawMilestone}` : rawMilestone.toUpperCase()) : null;
const outPath = option("--out", null);

const MILESTONE_ORDER = { M1: 1, M2: 2, M3: 3, M4: 4, M5: 5 };
function milestoneInScope(itemMs, cap) {
  if (!cap) return true;
  const a = MILESTONE_ORDER[String(itemMs || "").toUpperCase()] ?? 99;
  const b = MILESTONE_ORDER[String(cap).toUpperCase()] ?? 99;
  return a <= b;
}

const REQUIRED_PAGES = [
  "Processes",
  "Performance",
  "Services",
  "Startup",
  "Network",
  "History",
  "Components",
  "Settings",
  "About",
];

const STUB_PATTERNS = [
  { id: "todo-macro", regex: /\btodo!\s*\(/, reason: "Unimplemented todo!() macro in production code" },
  { id: "unimplemented-macro", regex: /\bunimplemented!\s*\(/, reason: "Unimplemented unimplemented!() macro in production code" },
  { id: "panic-stub", regex: /\bpanic!\s*\(\s*"[^"]*(not implemented|todo|stub|placeholder)/i, reason: "Placeholder panic!() in production code" },
  { id: "stub-comment", regex: /\/\/(?!\/)\s*(TODO|FIXME|STUB|PLACEHOLDER|NOT IMPLEMENTED)\b(:|\s|$)/, reason: "Unresolved TODO/FIXME/STUB/PLACEHOLDER comment" },
  {
    id: "noop-callback",
    regex: /\.(on_click|on_press|on_change|on_submit|on_select|on_action|on_key_down)\s*\(\s*(move\s*)?\|[^|]*\|\s*\{\s*\}\s*\)/,
    reason: "Decorative/no-op interactive callback handler",
  },
];

function gitHead() {
  try {
    return execFileSync("git", ["rev-parse", "HEAD"], { cwd: root, encoding: "utf8", windowsHide: true }).trim();
  } catch {
    return "unknown";
  }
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
  const idx = source.search(/#\[cfg\(test\)\]/);
  return idx >= 0 ? source.slice(0, idx) : source;
}

const failures = [];
const warnings = [];
const checks = [];

const targetDir = resolve(root, targetDirRel);
const srcDir = join(targetDir, "src");

// 1. Audit parity-manifest.json and/or PARITY-CHECKLIST.md
const absManifest = resolve(root, manifestPath);
const absChecklist = resolve(root, checklistPath);
let manifestSummary = null;
let extraForbiddenLiterals = [];

if (existsSync(absManifest)) {
  const manifest = JSON.parse(readFileSync(absManifest, "utf8"));
  if (Array.isArray(manifest.zeroCheatingContract?.forbiddenPatterns)) {
    extraForbiddenLiterals = manifest.zeroCheatingContract.forbiddenPatterns.filter((p) => typeof p === "string" && p.length > 0);
  }
  const items = Array.isArray(manifest) ? manifest : (manifest.items ?? manifest.features ?? []);
  const scopedItems = items.filter((it) => milestoneInScope(it.milestone, milestoneCap));
  const incomplete = [];
  const missingSymbols = [];
  const byStatus = {};
  for (const item of items) {
    const st = String(item.status ?? (item.implemented ? "implemented" : "pending")).toLowerCase();
    byStatus[st] = (byStatus[st] || 0) + 1;
  }
  for (const item of scopedItems) {
    const status = String(item.status ?? (item.implemented ? "implemented" : "pending")).toLowerCase();
    const id = item.id ?? item.name ?? JSON.stringify(item).slice(0, 60);
    const isDone = ["done", "implemented", "verified", "complete", "pass"].includes(status);
    if (!isDone) {
      incomplete.push({ id, milestone: item.milestone ?? null, status, category: item.category ?? "general" });
    }
    const sourceField = item.reactorSource ?? item.file;
    if (isDone && sourceField && typeof sourceField === "string") {
      const files = sourceField.split(",").map((s) => s.trim()).filter(Boolean);
      for (const rel of files) {
        // Handle shorthand like "src-reactor/src/foo.rs, bar.rs"
        const candidate = rel.includes("/") || rel.includes("\\") ? rel : join(targetDirRel, "src", rel);
        if (!existsSync(resolve(root, candidate)) && !existsSync(resolve(root, rel))) {
          missingSymbols.push({ id, file: rel, reason: "Referenced reactorSource file does not exist" });
        }
      }
    }
  }
  manifestSummary = {
    source: manifestPath,
    schemaVersion: manifest.schemaVersion ?? null,
    total: items.length,
    scopedTotal: scopedItems.length,
    milestoneCap,
    byStatus,
    incomplete: incomplete.length,
    missingSymbols: missingSymbols.length,
  };
  if (incomplete.length > 0 && mode !== "baseline-gpui") {
    failures.push({
      check: "parity-manifest-completeness",
      message: `${incomplete.length}/${scopedItems.length} in-scope features in ${manifestPath}${milestoneCap ? ` (<=${milestoneCap})` : ""} are not implemented/verified`,
      items: incomplete.slice(0, 50),
    });
  } else if (missingSymbols.length > 0 && mode !== "baseline-gpui") {
    failures.push({
      check: "parity-manifest-symbols",
      message: `${missingSymbols.length} implemented feature(s) in ${manifestPath} reference missing reactorSource files`,
      items: missingSymbols.slice(0, 50),
    });
  } else {
    checks.push({
      check: "parity-manifest",
      status: "pass",
      detail: `${scopedItems.length}/${items.length} items audited in ${manifestPath}${milestoneCap ? ` (<=${milestoneCap})` : ""} (${incomplete.length} incomplete)`,
    });
  }
} else if (existsSync(absChecklist)) {
  const md = readFileSync(absChecklist, "utf8");
  const unchecked = [];
  let checkedCount = 0;
  const lines = md.split(/\r?\n/);
  for (let i = 0; i < lines.length; i++) {
    const mUnchecked = lines[i].match(/^\s*[-*]\s+\[\s\]\s+(.+)$/);
    const mChecked = lines[i].match(/^\s*[-*]\s+\[[xX]\]\s+(.+)$/);
    if (mUnchecked) unchecked.push({ line: i + 1, item: mUnchecked[1].trim() });
    if (mChecked) checkedCount++;
  }
  manifestSummary = { source: checklistPath, checked: checkedCount, unchecked: unchecked.length };
  if (unchecked.length > 0 && mode !== "baseline-gpui") {
    failures.push({
      check: "parity-checklist-completeness",
      message: `${unchecked.length} unchecked item(s) remain in ${checklistPath} (${checkedCount} checked)`,
      items: unchecked.slice(0, 50),
    });
  } else {
    checks.push({
      check: "parity-checklist",
      status: "pass",
      detail: `${checkedCount} checked, ${unchecked.length} unchecked in ${checklistPath}`,
    });
  }
} else {
  if (mode === "baseline-gpui") {
    warnings.push(`Neither ${manifestPath} nor ${checklistPath} exists yet (Workstream 1 authoring in parallel); running source-level zero-stub & page coverage audit on ${targetDirRel}.`);
  } else {
    failures.push({
      check: "parity-manifest-present",
      message: `Missing ${manifestPath} and ${checklistPath} — cannot certify feature parity without Workstream 1's feature checklist`,
    });
  }
}

// 2. Scan Rust source files for stubs, no-op handlers, and all 9 Page::ALL variants
if (!existsSync(srcDir)) {
  failures.push({
    check: "frontend-src-present",
    message: `Source directory not found: ${relative(root, srcDir)}`,
  });
} else {
  const rsFiles = walkRsFiles(srcDir);
  const stubHits = [];
  const pagesHandled = new Set();

  for (const file of rsFiles) {
    const raw = readFileSync(file, "utf8");
    const prod = stripTestModules(raw);
    const lines = prod.split(/\r?\n/);

    for (const page of REQUIRED_PAGES) {
      if (new RegExp(`Page::${page}\\b`).test(prod)) {
        pagesHandled.add(page);
      }
    }

    for (let i = 0; i < lines.length; i++) {
      const line = lines[i];
      for (const pat of STUB_PATTERNS) {
        if (pat.regex.test(line)) {
          stubHits.push({
            file: relative(root, file).replace(/\\/g, "/"),
            line: i + 1,
            rule: pat.id,
            reason: pat.reason,
            snippet: line.trim().slice(0, 140),
          });
        }
      }
      for (const lit of extraForbiddenLiterals) {
        if (line.includes(lit)) {
          stubHits.push({
            file: relative(root, file).replace(/\\/g, "/"),
            line: i + 1,
            rule: "manifest-forbidden-pattern",
            reason: `Matched zeroCheatingContract forbidden pattern: ${lit}`,
            snippet: line.trim().slice(0, 140),
          });
        }
      }
    }
  }

  const missingPages = REQUIRED_PAGES.filter((p) => !pagesHandled.has(p));
  if (missingPages.length > 0) {
    failures.push({
      check: "all-9-pages-handled",
      message: `${targetDirRel}/src is missing Page::* handling for: ${missingPages.join(", ")}`,
      missingPages,
    });
  } else {
    checks.push({
      check: "all-9-pages-handled",
      status: "pass",
      detail: `All 9 Page::ALL variants handled in ${targetDirRel}/src (${REQUIRED_PAGES.join(", ")})`,
    });
  }

  if (stubHits.length > 0) {
    failures.push({
      check: "zero-stubs-and-noops",
      message: `Found ${stubHits.length} stub/todo/no-op violation(s) in ${targetDirRel}/src`,
      hits: stubHits,
    });
  } else {
    checks.push({
      check: "zero-stubs-and-noops",
      status: "pass",
      detail: `Scanned ${rsFiles.length} Rust files in ${targetDirRel}/src: 0 todo!/unimplemented!/stub/no-op handlers`,
    });
  }
}

const report = {
  gate: "gate2-zero-stub-feature",
  mode,
  commit: gitHead(),
  targetDir: targetDirRel,
  manifestSummary,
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

console.log(`[Gate 2: Zero-Stub Feature] ${report.passed ? "PASS" : "FAIL"} (mode=${mode}, target=${targetDirRel})`);
for (const c of checks) console.log(`  PASS  ${c.check}: ${c.detail}`);
for (const w of warnings) console.log(`  WARN  ${w}`);
for (const f of failures) {
  console.log(`  FAIL  ${f.check}: ${f.message}`);
  if (f.hits) for (const h of f.hits.slice(0, 20)) console.log(`        - ${h.file}:${h.line} [${h.rule}] ${h.snippet}`);
  if (f.items) for (const it of f.items.slice(0, 15)) console.log(`        - ${JSON.stringify(it)}`);
}

process.exit(report.passed ? 0 : 1);
