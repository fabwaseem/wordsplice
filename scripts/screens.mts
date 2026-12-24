// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

// Takes pictures of every main screen of the real app.
//   npx tsx scripts/screens.mts <light|dark> <width> <height> <folder> [names,...]
import { mkdirSync } from "node:fs";
import { resolve } from "node:path";
import { answer, clearDialogs, command, fixtures, launch, openSample, panel } from "../e2e/app";

const forced = process.env.FORCED === "1";
const [theme = "light", w = "1440", h = "900", out = "docs/screenshots", only] = process.argv.slice(2);
const want = only?.split(",");
mkdirSync(out, { recursive: true });
const a = await launch("screens");
const p = a.page;
await p.setViewportSize({ width: Number(w), height: Number(h) });
const shot = async (n: string, f: () => Promise<unknown> = async () => {}) => {
  try {
    await f();
    await p.waitForTimeout(280);
    if (!want || want.includes(n)) await p.screenshot({ path: resolve(out, `${n}-${theme}.png`), scale: "css" });
    const wide = await p.evaluate(() => document.documentElement.scrollWidth > innerWidth + 1);
    if (wide) console.log(n, "is wider than the window");
  } catch (e) {
    console.log(n, String(e).slice(0, 300));
  }
};
const key = (k: string) => p.keyboard.press(k);
const shut = () => key("Escape");
await p.emulateMedia({
  colorScheme: theme as "light" | "dark",
  ...(forced ? { forcedColors: "active", reducedMotion: "reduce" } : {}),
});
await shot("home");
await openSample(p);
await p.getByText("on target").waitFor({ timeout: 15000 });
await shot("tidy", () => panel(p, "Tidy"));
await shot("tidy-rules", () => p.getByRole("button", { name: "What to look for" }).click());
await p.getByRole("button", { name: /^Found/ }).click();
await p.getByRole("button", { name: "Apply 20" }).click();
await p.waitForTimeout(400);
await p.getByRole("button", { name: "Dismiss" }).click();
await p.getByText("on target").waitFor({ timeout: 15000 });
await shot("joins");
await shot("cuts-shown", () => key("x"));
await key("x");
await shot("listening", () => key("F8"));
await shut();
await shot("voices", () => panel(p, "Voices"));
await shot("music", async () => {
  await panel(p, "Music");
  await p.getByRole("tabpanel").getByRole("button", { name: /Opening/ }).first().click();
});
await shot("notes", () => panel(p, "Notes"));
const top = () => p.locator("[data-tape]").evaluate((e) => e.closest(".overflow-y-auto, .overflow-auto, [class*=overflow]")?.scrollTo(0, 0));
await top();
await shot("word", () => p.locator("#w5").dblclick());
await shut();
await shot("find", async () => {
  await key("Control+h");
  await p.keyboard.type("radio");
});
await shut();
await shot("menu", () => p.locator("#w8").click({ button: "right" }));
await shut();
await shot("loudness", () => p.getByRole("button", { name: "Loudness" }).click());
await shut();
await shot("export", () => key("Control+e"));
await shut();
await top();
await p.locator("#w14").click();
await p.locator("#w26").click({ modifiers: ["Shift"] });
await shot("clip", async () => {
  await command(p, "audiogram");
  await p.waitForTimeout(900);
});
await shut();
for (const [n, q] of [["history", "version hist"], ["next", "next episode"], ["models", "speech models"], ["shortcuts", "keyboard short"], ["settings", "settings"], ["record", "record"]] as const) {
  await shot(n, () => command(p, q));
  await shut();
}
answer(`${fixtures}/show/track0.wav`, `${fixtures}/show/track1.wav`);
await shot("import", async () => {
  await key("Control+i");
  await p.getByRole("button", { name: /Choose files/ }).click();
  await p.getByLabel("Who is speaking?").first().waitFor();
});
await shut();
await shot("palette", () => key("Control+k"));
await shut();
await key("Control+a");
await shot("all-cut", async () => {
  await key("Delete");
  await p.waitForTimeout(300);
});
await key("Control+z");
await p.getByRole("button", { name: "All projects" }).click();
await shot("shelf");
await p.getByRole("button", { name: "Import a recording" }).click();
await shot("import-empty");
await shut();
if (a.errors.length) console.log(a.errors);
await a.quit().catch((e) => console.log(String(e)));
clearDialogs();
process.exit(0);
