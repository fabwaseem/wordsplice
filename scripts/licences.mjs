// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

// Collects the licence of everything that ships into src-tauri/THIRD-PARTY.txt
// and stops if one does not fit a paid, closed program.
//   node scripts/licences.mjs
import { execFileSync, execSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const OK = /^(MIT|MIT-0|Apache-2\.0( WITH LLVM-exception)?|BSD-[123]-Clause|ISC|Zlib|0BSD|Unlicense|CC0-1\.0|BSL-1\.0|MPL-2\.0|Unicode-3\.0|Unicode-DFS-2016|OFL-1\.1|CDLA-Permissive-2\.0|bzip2-1\.0\.6)$/;
// One allowed choice is enough for "or"; "and" needs all of them.
const fits = (l) =>
  l
    .replace(/[()]/g, "")
    .split(/ OR |\//)
    .some((o) => o.split(" AND ").every((x) => OK.test(x.trim())));

const meta = JSON.parse(
  execFileSync("cargo", ["metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-pc-windows-msvc"], {
    cwd: "src-tauri",
    maxBuffer: 1 << 28,
    encoding: "utf8",
  }),
);
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
const seen = new Set();
const walk = (id) => {
  if (seen.has(id)) return;
  seen.add(id);
  for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) walk(d.pkg);
};
walk(meta.resolve.root);
const text = (dir) =>
  (existsSync(dir) ? readdirSync(dir) : [])
    .filter((f) => /^(licen[cs]e|copying|notice|unlicense)/i.test(f) && !/\.(rs|js|json|toml)$/.test(f))
    .map((f) => {
      try {
        return readFileSync(join(dir, f), "utf8").replace(/\r/g, "").trim();
      } catch {
        return "";
      }
    })
    .filter(Boolean);
const list = meta.packages
  .filter((p) => seen.has(p.id) && p.id !== meta.resolve.root)
  .map((p) => ({ name: p.name, version: p.version, licence: p.license ?? "see text", from: p.repository ?? "", dir: dirname(p.manifest_path) }));
const npm = JSON.parse(execSync("pnpm licenses list --prod --json", { encoding: "utf8", maxBuffer: 1 << 26 }));
for (const [licence, all] of Object.entries(npm))
  for (const p of all)
    list.push({ name: p.name, version: p.versions.join(", "), licence, from: p.homepage ?? "", dir: p.paths[0] });
const bad = list.filter((p) => !fits(p.licence));
if (bad.length) {
  console.error("These do not fit:", bad.map((p) => `${p.name} (${p.licence})`).join(", "));
  process.exitCode = 1;
}
const byText = new Map();
for (const p of list.sort((a, b) => a.name.localeCompare(b.name)))
  for (const t of text(p.dir)) byText.set(t, [...(byText.get(t) ?? []), `${p.name} ${p.version}`]);
const rule = `\n${"-".repeat(78)}\n`;
const whisper = text("src-tauri/vendor/whisper-rs-sys/whisper.cpp");
writeFileSync(
  "src-tauri/THIRD-PARTY.txt",
  [
    "Wordsplice contains the work of others. Thank you.\n",
    "Speech recognition: whisper.cpp (MIT). Speech models, downloaded on request: Whisper by OpenAI (MIT).",
    "Typeface: Bricolage Grotesque by Mathieu Triay (SIL Open Font License 1.1).",
    "Parts under the Mozilla Public License 2.0 are used unchanged. Their source is at the address given.\n",
    ...list.map((p) => `${p.name} ${p.version}  ${p.licence}  ${p.from}`),
    ...whisper.map((t) => `${rule}whisper.cpp\n\n${t}`),
    `${rule}Bricolage Grotesque\n\n${readFileSync("src-tauri/assets/BRICOLAGE-OFL.txt", "utf8")}`,
    ...[...byText].map(([t, who]) => `${rule}${who.join(", ")}\n\n${t}`),
  ].join("\n"),
);
console.log(`${list.length} packages, ${byText.size} licence texts`);
