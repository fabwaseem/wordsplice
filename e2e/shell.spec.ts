// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { type App, answer, clearDialogs, command, dialogs, launch, made, openSample } from "./app";

let a: App;
test.describe.configure({ mode: "serial" });
test.beforeAll(async () => {
  clearDialogs();
  a = await launch("shell");
});
test.afterAll(async () => {
  await a.quit();
  clearDialogs();
  expect(a.errors).toEqual([]);
});

test("the first screen can be tried at once, and the sample is ready in seconds", async () => {
  const p = a.page;
  await p.getByRole("button", { name: "uh,", exact: true }).click();
  await expect(p.getByRole("button", { name: "uh, cut" })).toHaveAttribute("aria-pressed", "true");
  const t = Date.now();
  await openSample(p);
  console.log("sample on screen after", Date.now() - t, "ms");
  expect(Date.now() - t).toBeLessThan(15_000);
});

test("theme and script size change at once and are remembered", async () => {
  const p = a.page;
  await p.keyboard.press("Control+,");
  await p.getByRole("button", { name: "Dark", exact: true }).click();
  await expect(p.locator("html")).toHaveAttribute("data-theme", "dark");
  const w = async () => (await p.locator("#w0").boundingBox())?.width ?? 0;
  const old = await w();
  await p.getByRole("slider", { name: "Size of the script" }).focus();
  await p.keyboard.press("End");
  await expect.poll(w).toBeGreaterThan(old * 1.2);
  await p.keyboard.press("Home");
  await p.getByRole("tab", { name: "Your data" }).click();
  await expect(p.getByText(/used/)).toBeVisible();
  await p.getByRole("tab", { name: "About" }).click();
  await expect(p.getByRole("button", { name: "See releases" })).toBeEnabled();
  await p.keyboard.press("Escape");
});

test("the palette finds commands and projects, and the shortcuts sheet opens", async () => {
  const p = a.page;
  await command(p, "keyb short");
  await expect(p.getByRole("dialog").getByText("Listen to the joins that need an ear")).toBeVisible();
  await p.keyboard.press("Escape");
  await p.keyboard.press("Control+k");
  await p.keyboard.type("zzzz");
  await expect(p.getByText("Nothing matches. Try another word.")).toBeVisible();
  await p.keyboard.press("Escape");
});

test("a project is renamed, copied, packed, binned, brought back and opened from a file", async () => {
  const p = a.page;
  const n = p.getByRole("textbox", { name: "Project name" });
  await n.fill("Radio show 7");
  await n.press("Enter");
  await command(p, "project file");
  await expect.poll(() => made().length, { timeout: 20_000 }).toBeGreaterThan(0);
  const pack = made()[0] ?? "";
  console.log("packed as", pack);
  await p.getByRole("button", { name: "All projects" }).click();
  const row = p.getByRole("listitem").filter({ hasText: "Radio show 7" });
  await row
    .first()
    .getByRole("button", { name: /^More for/ })
    .click();
  await p.getByRole("menuitem", { name: "Make a copy" }).click();
  await expect(row).toHaveCount(2);
  await row
    .first()
    .getByRole("button", { name: /^More for/ })
    .click();
  await p.getByRole("menuitem", { name: "Move to the bin" }).click();
  await expect(row).toHaveCount(1);
  await p.getByRole("button", { name: /in the bin/ }).click();
  await p
    .getByRole("listitem")
    .getByRole("button", { name: /^More for/ })
    .click();
  await p.getByRole("menuitem", { name: "Delete for good" }).click();
  await p.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(p.getByText("The bin is empty.")).toBeVisible();
  await p.getByRole("button", { name: "Back to projects" }).click();
  answer(resolve(dialogs, pack));
  await p.keyboard.press("Control+o");
  await expect(row).toHaveCount(2, { timeout: 20_000 });
});

test("the next episode keeps the voices, the music and the settings", async () => {
  const p = a.page;
  await p.getByRole("listitem").filter({ hasText: "Radio show 7" }).getByRole("button").first().click();
  await p.locator("#w5").waitFor();
  await command(p, "next episode");
  await expect(p.getByRole("textbox", { name: "Name of the new episode" })).toHaveValue("Radio show 8");
  await p.getByRole("button", { name: "Start it" }).click();
  await expect(p.getByRole("dialog", { name: "Import recordings" })).toBeVisible();
  await p.keyboard.press("Escape");
  await p.getByRole("tab", { name: "Music" }).click();
  await expect(p.getByRole("tabpanel").getByText("Opening")).toBeVisible();
  await expect(p.getByRole("tabpanel").getByText("Closing")).toBeVisible();
  await p.getByRole("tab", { name: "Voices" }).click();
  await expect(p.getByRole("tabpanel").getByText("Nora Bell").first()).toBeVisible();
  await p.getByRole("button", { name: "All projects" }).click();
});

test("the window, the view and the settings are the same after a restart", async () => {
  test.setTimeout(60_000);
  await a.quit();
  a = await launch("shell", { fresh: false });
  await expect(a.page.locator("html")).toHaveAttribute("data-theme", "dark");
  await expect(a.page.getByRole("listitem").filter({ hasText: "Radio show" })).toHaveCount(3);
});
