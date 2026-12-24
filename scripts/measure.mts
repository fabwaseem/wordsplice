// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

// Measures the app on this computer. Uses generated speech.
//   npx tsx scripts/measure.mts            small things, with the sample
//   npx tsx scripts/measure.mts long       a 45-minute recording, up to its joins
//   npx tsx scripts/measure.mts finish     the same project, opened again and exported
// EXE and EMBEDDED choose the program, see e2e/app.ts. The long run needs a build
// that answers file dialogs from a folder: a debug build, or --features scripted.
import { spawnSync } from "node:child_process";
import { cpus } from "node:os";
import { answer, type App, clearDialogs, command, fixtures, giveModel, launch, made, openSample, panel, tape, total } from "../e2e/app";

const part = process.argv[2] ?? "short";
const row = (what: string, v: string) => console.log(`${what}: ${v}`);
const since = (t: number) => `${((performance.now() - t) / 1000).toFixed(2)} s`;
const middle = (v: number[]) => v.sort((a, b) => a - b)[v.length >> 1] ?? 0;
function load() {
  const read = () => cpus().map((c) => [c.times.idle, Object.values(c.times).reduce((a, b) => a + b, 0)] as const);
  const a = read();
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 1500);
  const b = read();
  const idle = b.reduce((s, x, i) => s + x[0] - (a[i]?.[0] ?? 0), 0);
  const all = b.reduce((s, x, i) => s + x[1] - (a[i]?.[1] ?? 0), 0);
  return `${Math.round(100 - (idle / all) * 100)}% of the processor was busy with other work`;
}
/** Private memory of the app and its web view, MB. */
function memory(pid: number) {
  const ps = `$all=Get-CimInstance Win32_Process; $ids=@(${pid}); do { $n=$ids.Count; $ids=@($ids + ($all | ? { $ids -contains $_.ParentProcessId } | % ProcessId) | select -Unique) } while ($ids.Count -gt $n); $p=Get-Process -Id $ids -ErrorAction SilentlyContinue; "$([int](($p | ? Id -eq ${pid}).PrivateMemorySize64/1MB)) $([int](($p | measure PrivateMemorySize64 -Sum).Sum/1MB))"`;
  const [own, all] = spawnSync("powershell", ["-NoProfile", "-c", ps]).stdout.toString().trim().split(" ");
  return `${own} MB in the app, ${all} MB with the web view`;
}
/** Milliseconds from a key press until the running time on screen changes. */
async function cut(a: App, id: string) {
  await a.page.locator(id).click();
  return a.page.evaluate(async () => {
    const at = () => document.body.innerText.match(/of \d+:[\d:.]+/)?.[0];
    const el = document.querySelector("[data-tape]");
    const n = el?.textContent;
    const t = performance.now();
    el?.dispatchEvent(new KeyboardEvent("keydown", { key: "Delete", bubbles: true }));
    let seen = 0;
    while (performance.now() - t < 5000) {
      await new Promise(requestAnimationFrame);
      if (!seen && el?.textContent !== n) seen = performance.now() - t;
      if (seen) return seen;
    }
    return at() ? 5000 : 0;
  });
}
async function scroll(a: App) {
  return a.page.evaluate(async () => {
    let box = document.querySelector("[data-tape]") as HTMLElement | null;
    while (box && box.scrollHeight <= box.clientHeight + 4) box = box.parentElement;
    const gaps: number[] = [];
    let last = await new Promise<number>(requestAnimationFrame);
    for (let i = 0; i < 180; i++) {
      box?.scrollBy(0, 90);
      const t = await new Promise<number>(requestAnimationFrame);
      gaps.push(t - last);
      last = t;
    }
    gaps.sort((x, y) => x - y);
    return `${gaps[90]?.toFixed(1)} ms a frame, slowest twentieth ${gaps[171]?.toFixed(1)} ms`;
  });
}

// tsx names inner functions through a helper that the page does not have.
const helper = (a: App) => a.page.evaluate("globalThis.__name = (f) => f");

row("Load", load());
if (part === "short") {
  const starts: number[] = [];
  let a: App | undefined;
  for (let i = 0; i < 5; i++) {
    await a?.quit();
    const t = performance.now();
    a = await launch("measure", { fresh: i === 0 });
    starts.push(performance.now() - t);
  }
  if (!a) throw new Error("not started");
  row("First start, new data folder", `${((starts[0] ?? 0) / 1000).toFixed(2)} s`);
  row("Later starts, middle of four", `${(middle(starts.slice(1)) / 1000).toFixed(2)} s`);
  await a.page.waitForTimeout(8000);
  row("Memory at rest, first screen", memory(a.pid));
  const t = performance.now();
  await openSample(a.page);
  row("Sample open with words", since(t));
  await a.page.getByText("on target").waitFor({ timeout: 20_000 });
  row("Sample measured for loudness", since(t));
  await a.page.waitForTimeout(8000);
  row("Memory at rest, sample open", memory(a.pid));
  await helper(a);
  row("Delete to changed tape", `${(await cut(a, "#w5")).toFixed(0)} ms`);
  row("Scroll", await scroll(a));
  await a.quit();
} else if (part === "long") {
  let a = await launch("long");
  await a.quit();
  giveModel("long");
  a = await launch("long", { fresh: false });
  const p = a.page;
  const all = performance.now();
  answer(`${fixtures}/long/episode.wav`);
  await p.getByRole("button", { name: "Import a recording" }).click();
  await p.getByRole("button", { name: /Choose files/ }).click();
  await p.getByLabel("Who is speaking?").fill("Theo");
  let t = performance.now();
  await p.getByRole("dialog").getByRole("button", { name: "Import", exact: true }).click();
  await p.getByText(/^of 4\d:/).waitFor({ timeout: 300_000 });
  row("Copied, decoded, ready to play", since(t));
  t = performance.now();
  // Until then the tape shows blocks of sound without words.
  await tape(p).getByText(/machines/i).first().waitFor({ timeout: 3_000_000 });
  row("Words on the tape", since(t));
  row("Load after that", load());
  row("Memory after that", memory(a.pid));
  row("Length on screen", `${await total(p)} s`);
  t = performance.now();
  await panel(p, "Tidy");
  const apply = p.getByRole("button", { name: /^Apply \d/ });
  await apply.waitFor({ timeout: 60_000 });
  row("Tidy found things in", since(t));
  row("Tidy button", await apply.innerText());
  t = performance.now();
  await apply.click();
  await p.getByRole("tab", { name: "Joins" }).click();
  await p.getByText(/need your ear|needs your ear|No join stands out/).waitFor({ timeout: 120_000 });
  row("All joins placed and judged in", since(t));
  row("Joins", (await p.getByRole("tabpanel").innerText()).split("\n").slice(0, 2).join(" "));
  row("New length", `${await total(p)} s`);
  await tape(p).focus();
  await p.keyboard.press("Control+Home");
  await helper(a);
  row("Delete to changed tape", `${(await cut(a, '[role="option"] >> nth=6')).toFixed(0)} ms`);
  row("Scroll", await scroll(a));
  row("Up to here, without listening", since(all));
  await a.quit();
} else {
  let t = performance.now();
  const a = await launch("long", { fresh: false });
  row("Start with that project on the shelf", since(t));
  const p = a.page;
  t = performance.now();
  await p.getByRole("button", { name: /Recording of/ }).first().click();
  await tape(p).locator('[role="option"]').first().waitFor({ timeout: 60_000 });
  row("Opened again", since(t));
  await p.waitForTimeout(3000);
  row("Joins", (await p.getByRole("tabpanel").innerText()).split("\n").slice(0, 2).join(" "));
  await p.keyboard.press("Control+e");
  await p.waitForTimeout(500);
  t = performance.now();
  await p.getByRole("button", { name: "Export the folder" }).click();
  await p
    .getByRole("button", { name: /Show/ })
    .filter({ hasText: /file|folder/i })
    .first()
    .waitFor({ timeout: 600_000 });
  row("Files made", made().join(", "));
  row("MP3, chapters and texts in a folder", since(t));
  row("Memory at the end", memory(a.pid));
  await a.quit();
}
clearDialogs();
process.exit(0);
