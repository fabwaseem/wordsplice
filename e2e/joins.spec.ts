// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { expect, test } from "@playwright/test";
import { type App, command, launch, openSample, panel, total } from "./app";

let a: App;
test.describe.configure({ mode: "serial" });
test.beforeAll(async () => {
  a = await launch("joins");
  await openSample(a.page);
});
test.afterAll(async () => {
  await a.quit();
  expect(a.errors).toEqual([]);
});

test("fillers, long pauses and repeats are found, reviewed one by one, then applied together", async () => {
  const p = a.page;
  const before = await total(p);
  await panel(p, "Tidy");
  const apply = p.getByRole("button", { name: /^Apply/ });
  await expect(apply).toHaveText(/^Apply 20/);
  await expect(p.getByText("Filler words")).toBeVisible();
  await expect(p.getByText("Long pauses")).toBeVisible();
  await expect(p.getByText("Repeated words")).toBeVisible();
  // Nothing changes until it is applied, and one can be left out.
  expect(await total(p)).toBe(before);
  await p.getByRole("checkbox", { name: "Apply: um," }).first().click();
  await expect(apply).toHaveText(/^Apply 19/);
  await p.getByRole("checkbox", { name: "Apply: um," }).first().click();
  await apply.click();
  await expect(p.getByText(/20 places tidied/)).toBeVisible();
  await expect.poll(() => total(p)).toBeLessThan(before - 10);
  await p.keyboard.press("Control+z");
  await expect.poll(() => total(p)).toBe(before);
  await p.keyboard.press("Control+y");
  await expect.poll(() => total(p)).toBeLessThan(before - 10);
});

test("the rules can be changed", async () => {
  const p = a.page;
  await panel(p, "Tidy");
  await p.getByRole("button", { name: "What to look for" }).click();
  await p.getByLabel("Your own filler words").fill("radio, winter");
  await p.getByRole("button", { name: /^Found/ }).click();
  await expect(p.getByRole("checkbox", { name: /Apply: winter/ })).toBeVisible();
  await p.getByRole("button", { name: "What to look for" }).click();
  await p.getByLabel("Your own filler words").fill("");
});

test("only the joins that need an ear are played, and each can be approved, moved or undone", async () => {
  const p = a.page;
  await panel(p, "Joins");
  const head = p.getByRole("heading", { name: /need your ear/ });
  const n = Number((await head.innerText()).match(/\d+/)?.[0]);
  expect(n).toBeGreaterThan(0);
  // Fewer than half of the 21: the others are not worth anybody's time.
  expect(n).toBeLessThan(11);
  await p.keyboard.press("F8");
  await expect(p.getByRole("heading", { name: `Join 1 of ${n}` })).toBeVisible();
  await expect(p.getByRole("button", { name: "Pause", exact: true })).toBeVisible();
  // Another place gives a different cut, and says which one it is.
  await p.keyboard.press("t");
  await expect(p.getByText("Place 2 of 5.")).toBeVisible();
  await p.keyboard.press("Enter");
  await expect(p.getByRole("heading", { name: `Join 2 of ${n}` })).toBeVisible();
  await expect(p.getByText("1 join approved so far")).toBeVisible();
  // Bringing the words back removes the join.
  const before = await total(p);
  await p.keyboard.press("b");
  await expect.poll(() => total(p)).toBeGreaterThanOrEqual(before);
  await p.keyboard.press("Escape");
  await expect(p.getByRole("heading", { name: /need|stands out/ })).toBeVisible();
  // The page hears of the new joins a moment after the edit.
  await expect
    .poll(async () =>
      Number((await p.getByRole("heading", { name: /need|stands out/ }).innerText()).match(/\d+/)?.[0] ?? 0),
    )
    .toBeLessThanOrEqual(n - 2);
});

test("strict asks about more joins, and the choice is kept", async () => {
  const p = a.page;
  await p.getByRole("tab", { name: "Joins" }).click();
  const n = async () =>
    Number((await p.getByRole("tab", { name: "Joins" }).innerText()).match(/\d+/)?.[0] ?? 0);
  const usual = await n();
  await p.getByRole("switch", { name: "Strict" }).click();
  await expect.poll(n).toBeGreaterThan(usual);
  await p.getByRole("switch", { name: "Strict" }).click();
  await expect.poll(n).toBe(usual);
});

test("every join can be played in a row by itself", async () => {
  const p = a.page;
  await command(p, "listen to every join");
  await expect(p.getByRole("heading", { name: /^Join 1 of/ })).toBeVisible();
  await expect(p.getByRole("switch", { name: "Go on by itself" })).toBeChecked();
  await expect(p.getByRole("heading", { name: /^Join [23] of/ })).toBeVisible({ timeout: 15_000 });
  await p.keyboard.press("Escape");
});
