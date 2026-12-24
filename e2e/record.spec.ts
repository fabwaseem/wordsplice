// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { clearDialogs, giveModel, launch, total } from "./app";

test.afterAll(clearDialogs);

// Debug builds never open a real microphone: they hear the fixture files.
test("a recording can be paused, survives a crash, and becomes words", async () => {
  test.setTimeout(110_000);
  let a = await launch("record");
  await a.quit();
  giveModel("record");
  a = await launch("record", { fresh: false });
  let p = a.page;
  await p.getByRole("button", { name: "Record", exact: true }).first().click();
  await p.getByRole("textbox", { name: "Who is speaking?" }).fill("Theo");
  await p.getByRole("checkbox", { name: "Also record the sound of this computer" }).click();
  await p.getByRole("button", { name: "Start recording" }).click();
  const bar = p.getByRole("region", { name: "Recording" });
  const time = bar.getByRole("timer");
  await expect(time).toHaveText(/0:0[3-9]/, { timeout: 12_000 });
  await bar.getByRole("button", { name: "Pause" }).click();
  await expect(bar.getByText("Paused")).toBeVisible();
  const at = await time.innerText();
  await p.waitForTimeout(1500);
  expect(await time.innerText()).toBe(at);
  await bar.getByRole("button", { name: "Go on" }).click();
  await expect(time).toHaveText(/0:0[7-9]/, { timeout: 12_000 });
  // The power goes. What was said so far is on the disk.
  await a.kill();
  a = await launch("record", { fresh: false });
  p = a.page;
  await p.getByRole("listitem").getByRole("button").first().click();
  await expect(p.getByText(/^of 0:0[5-9]/)).toBeVisible({ timeout: 20_000 });
  expect(await total(p)).toBeGreaterThan(4);
  await expect(p.getByRole("option", { name: /Welcome/ }).first()).toBeVisible({ timeout: 60_000 });
  // A second one is stopped as usual, and a third thrown away.
  const before = await total(p);
  await p.keyboard.press("Control+r");
  await p.getByRole("button", { name: "Start recording" }).click();
  await expect(p.getByRole("timer").first()).toHaveText(/0:0[2-9]/, { timeout: 12_000 });
  await p.getByRole("button", { name: "Stop and keep" }).click();
  await expect.poll(() => total(p), { timeout: 20_000 }).toBeGreaterThan(before);
  // On the tape the silence between two recordings is trimmed. The file keeps it all.
  const dir = resolve(a.data, "projects");
  const own = resolve(dir, readdirSync(dir)[0] ?? "");
  const files = readdirSync(own).filter((f) => f.endsWith(".wav"));
  expect(files).toHaveLength(3);
  for (const f of files) {
    const b = readFileSync(resolve(own, f));
    const seconds = (b.length - 44) / b.readUInt32LE(28);
    expect(seconds, f).toBeGreaterThan(1.8);
  }
  await p.keyboard.press("Control+r");
  await p.getByRole("button", { name: "Start recording" }).click();
  await p.getByRole("button", { name: "Discard" }).click();
  await p.getByRole("button", { name: "Discard it" }).click();
  await expect(p.getByRole("region", { name: "Recording" })).toHaveCount(0);
  await a.quit();
  expect(a.errors).toEqual([]);
});
