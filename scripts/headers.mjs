// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

// Fails if a source file has no copyright header:  node scripts/headers.mjs
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const SKIP = new Set(["node_modules", "target", "dist", "release", "gen", "vendor"]);
const files = (dir) =>
  readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    if (e.name.startsWith(".") || SKIP.has(e.name)) return [];
    const p = join(dir, e.name);
    return e.isDirectory() ? files(p) : /\.(rs|tsx?|m[jt]s|css|py|sh)$/.test(e.name) ? [p] : [];
  });
const bad = files(".").filter((f) => {
  const head = readFileSync(f, "utf8").slice(0, 1500);
  return !head.includes("SPDX-License-Identifier: AGPL-3.0-only") || !head.includes("Waseem Anjum");
});
if (bad.length) {
  console.error(`No copyright header:\n${bad.join("\n")}`);
  process.exit(1);
}
console.log("Every source file has its copyright header.");
