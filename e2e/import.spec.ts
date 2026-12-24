// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, type Page, test } from "@playwright/test";
import {
  type App,
  answer,
  clearDialogs,
  command,
  dialogs,
  fixtures,
  giveModel,
  launch,
  made,
  model,
  panel,
  tape,
  total,
} from "./app";

let a: App;
test.describe.configure({ mode: "serial" });
test.afterAll(clearDialogs);

const words = (p: Page) =>
  p.evaluate(() =>
    [...document.querySelectorAll('[role="option"]')].map((x) => x.textContent ?? "").join(" "),
  );
const plain = (t: string) =>
  t
    .toLowerCase()
    .replace(/[^a-z ]/g, " ")
    .split(/\s+/)
    .filter(Boolean);
/** Share of the true words that were found in order. */
function found(truth: string[], got: string[]) {
  const row = new Array(got.length + 1).fill(0);
  for (const t of truth) {
    let left = 0;
    for (let i = 1; i <= got.length; i++) {
      const up = row[i];
      row[i] = got[i - 1] === t ? left + 1 : Math.max(up, row[i - 1]);
      left = up;
    }
  }
  return row[got.length] / truth.length;
}
const truth = (dir: string, track?: number) =>
  (
    JSON.parse(readFileSync(resolve(fixtures, dir, "truth.json"), "utf8")).words as {
      text: string;
      track: number;
    }[]
  )
    .filter((w) => track === undefined || w.track === track)
    .flatMap((w) => plain(w.text));

test("without a model the recording is kept and plays, and the next step is one button", async () => {
  a = await launch("import");
  const p = a.page;
  answer(resolve(fixtures, "talk/track0.wav"));
  await p.getByRole("button", { name: "Import a recording" }).click();
  await p.getByRole("button", { name: /Choose files/ }).click();
  await p.getByLabel("Who is speaking?").fill("Mara");
  await p.getByRole("dialog").getByRole("button", { name: "Import", exact: true }).click();
  await expect(p.getByText(/needs a speech model once/)).toBeVisible({ timeout: 25_000 });
  await expect(p.getByRole("button", { name: "Download 60 MB" })).toBeVisible();
  await expect.poll(() => total(p)).toBeGreaterThan(20);
  await expect(p.getByRole("button", { name: "Play", exact: true })).toBeEnabled();
});

test("a model file can be added by hand, and the words appear on the tape", async () => {
  test.setTimeout(75_000);
  const p = a.page;
  await p.getByRole("button", { name: "Other models" }).click();
  answer(resolve(fixtures, "show/track0.wav"));
  await p.getByRole("button", { name: "Add a file" }).click();
  await expect(p.getByText(/does not match|not a speech model|not match/i).first()).toBeVisible();
  answer(model);
  await p.getByRole("button", { name: "Add a file" }).click();
  await expect(p.getByText("in use")).toBeVisible({ timeout: 15_000 });
  await p.keyboard.press("Escape");
  const now = p.getByRole("button", { name: "Transcribe now" });
  if (await now.isVisible().catch(() => false)) await now.click();
  await expect.poll(async () => plain(await words(p)).length, { timeout: 60_000 }).toBeGreaterThan(60);
  const share = found(truth("talk").slice(0, 60), plain(await words(p)));
  console.log("talk, words on screen found:", share.toFixed(3));
  expect(share).toBeGreaterThan(0.85);
  await a.quit();
  expect(a.errors).toEqual([]);
});

test("two microphones become two voices, and an exported edit really lost the words", async () => {
  test.setTimeout(170_000);
  a = await launch("two", { fresh: true });
  await a.quit();
  giveModel("two");
  a = await launch("two", { fresh: false });
  const p = a.page;
  answer(resolve(fixtures, "show/track0.wav"), resolve(fixtures, "show/track1.wav"));
  await p.getByRole("button", { name: "Import a recording" }).click();
  await p.getByRole("button", { name: /Choose files/ }).click();
  const who = p.getByLabel("Who is speaking?");
  await who.nth(0).fill("Theo");
  await who.nth(1).fill("Nora");
  await expect(p.getByRole("button", { name: "Recorded at the same time" })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await p.getByRole("dialog").getByRole("button", { name: "Import", exact: true }).click();
  await tape(p)
    .getByText(/machines/i)
    .first()
    .waitFor({ timeout: 80_000 });
  await panel(p, "Voices");
  await expect(p.getByRole("tabpanel").getByText("Nora").first()).toBeVisible();
  // Cut a whole sentence and export.
  await p.keyboard.press("Control+f");
  await p.getByRole("textbox", { name: "Find words" }).fill("sewing");
  await p.keyboard.press("Enter");
  await p.keyboard.press("Escape");
  await p.locator('[role="option"]', { hasText: "sewing" }).first().click();
  await p.keyboard.press("Shift+End");
  await p.keyboard.press("Delete");
  await p.waitForTimeout(400);
  await p.keyboard.press("Control+e");
  await p.getByRole("button", { name: "Audio only" }).click();
  await p.getByRole("combobox", { name: "Format" }).click();
  await p.getByRole("option", { name: "WAV, 16-bit" }).click();
  await p.getByRole("button", { name: "Export the audio" }).click();
  await expect
    .poll(() => made().length, {
      timeout: 30_000,
    })
    .toBe(1);
  // The exported file goes back in as a new recording: what does an outsider hear?
  const f = made().find((x) => x.endsWith(".wav")) ?? "";
  const file = resolve(dialogs, f);
  expect(existsSync(file)).toBe(true);
  await p.getByRole("button", { name: "All projects" }).click();
  answer(file);
  await p.getByRole("button", { name: "Import a recording" }).click();
  await p.getByRole("button", { name: /Choose files/ }).click();
  await p.getByLabel("Who is speaking?").fill("Mix");
  await p.getByRole("dialog").getByRole("button", { name: "Import", exact: true }).click();
  await tape(p)
    .getByText(/machines/i)
    .first()
    .waitFor({ timeout: 80_000 });
  await tape(p)
    .press("Control+End")
    .catch(() => {});
  const heard = plain(await words(p));
  await command(p, "find words");
  await p.getByRole("textbox", { name: "Find words" }).fill("sewing");
  await expect(p.getByText(/^(0 of 0|Not found|No match)/i).first()).toBeVisible();
  console.log("heard on screen", heard.length);
  await a.quit();
  expect(a.errors).toEqual([]);
});
