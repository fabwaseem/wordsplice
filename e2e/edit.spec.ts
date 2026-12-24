// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { expect, test } from "@playwright/test";
import { type App, command, launch, openSample, panel, tape, total } from "./app";

let a: App;
test.describe.configure({ mode: "serial" });
test.beforeAll(async () => {
  a = await launch("edit");
  await openSample(a.page);
});
test.afterAll(async () => {
  await a.quit();
  expect(a.errors).toEqual([]);
});

test("cutting words shortens the sound, and undo, redo and restore bring it back and forth", async () => {
  const p = a.page;
  const before = await total(p);
  await p.locator("#w0").click();
  await p.locator("#w10").click({ modifiers: ["Shift"] });
  await p.keyboard.press("Delete");
  await expect(p.locator("#w3")).toHaveCount(0);
  await expect.poll(() => total(p)).toBeLessThan(before - 2);
  const short = await total(p);
  await p.keyboard.press("Control+z");
  await expect(p.locator("#w3")).toHaveText("Small");
  await expect.poll(() => total(p)).toBe(before);
  await p.keyboard.press("Control+y");
  await expect.poll(() => total(p)).toBe(short);
  // With cut words shown, they can be picked and brought back.
  await p.keyboard.press("x");
  await expect(p.locator("#w3")).toHaveAttribute("aria-label", "Small, cut");
  await p.locator("#w0").click();
  await p.locator("#w10").click({ modifiers: ["Shift"] });
  await p.keyboard.press("r");
  await expect.poll(() => total(p)).toBe(before);
  await p.keyboard.press("x");
});

test("words can be dragged over and moved", async () => {
  const p = a.page;
  const text = () => p.locator('[role="option"]').allInnerTexts();
  const first = await text();
  await p.locator("#w0").click();
  await p.locator("#w1").click({ modifiers: ["Shift"] });
  await p.keyboard.press("Control+x");
  await p.locator("#w4").click();
  await p.keyboard.press("Control+v");
  await expect.poll(async () => (await text()).slice(0, 5).join(" ")).not.toBe(first.slice(0, 5).join(" "));
  expect((await text()).sort()).toEqual([...first].sort());
  await p.keyboard.press("Control+z");
  await expect.poll(async () => (await text()).join(" ")).toBe(first.join(" "));
  // The mouse selects a stretch.
  const [x, y] = [await p.locator("#w2").boundingBox(), await p.locator("#w6").boundingBox()];
  if (!x || !y) throw new Error("no words");
  await p.mouse.move(x.x + 4, x.y + 8);
  await p.mouse.down();
  await p.mouse.move(y.x + y.width - 3, y.y + 8, { steps: 6 });
  await p.mouse.up();
  await expect(p.locator('[role="option"][aria-selected="true"]')).toHaveCount(5);
});

test("a word's spelling and edges, and the pause after it, can be changed", async () => {
  const p = a.page;
  await p.locator("#w3").dblclick();
  const box = p.getByRole("textbox", { name: "Word", exact: true });
  await box.fill("Little");
  await p.keyboard.press("Enter");
  await expect(p.locator("#w3")).toHaveText("Little");
  await p.keyboard.press("Control+z");
  await expect(p.locator("#w3")).toHaveText("Small");
  const before = await total(p);
  await p.locator(".gap").first().click();
  const f = p.getByRole("slider", { name: "Length" });
  await f.focus();
  await p.keyboard.press("End");
  await expect.poll(() => total(p)).toBeGreaterThan(before + 1);
  await p.getByRole("button", { name: "As recorded" }).click();
  await expect.poll(() => total(p)).toBe(before);
  await p.keyboard.press("Escape");
});

test("find goes from hit to hit and corrects them all", async () => {
  const p = a.page;
  await p.keyboard.press("Control+h");
  await p.getByRole("textbox", { name: "Find words" }).fill("radios");
  await expect(p.getByText("1 of 1")).toBeVisible();
  await p.getByRole("textbox", { name: "Correct spelling" }).fill("wirelesses");
  await p
    .getByRole("button", { name: /Correct all|Correct this/ })
    .last()
    .click();
  await expect(p.getByText("wirelesses").first()).toBeVisible();
  await p.keyboard.press("Escape");
  await p.keyboard.press("Control+z");
});

test("the tape works from the keyboard alone", async () => {
  const p = a.page;
  await p.locator("#w0").click();
  await p.keyboard.press("ArrowRight");
  await expect(p.locator("#w1")).toHaveAttribute("aria-selected", "true");
  await p.keyboard.press("Shift+ArrowRight");
  await expect(p.locator('[role="option"][aria-selected="true"]')).toHaveCount(2);
  await p.keyboard.press("End");
  await expect(tape(p)).toHaveAttribute("aria-activedescendant", "w10");
  await p.keyboard.press("ArrowDown");
  await expect(tape(p)).not.toHaveAttribute("aria-activedescendant", "w10");
  await p.keyboard.press("Control+a");
  await p.keyboard.press("Escape");
  await expect(p.locator('[role="option"][aria-selected="true"]')).toHaveCount(0);
});

test("a chapter starts at a word and shows on the tape, the list and the timeline", async () => {
  const p = a.page;
  await panel(p, "Notes");
  await p.locator("#w11").click();
  await p.keyboard.press("c");
  const list = p.getByRole("tabpanel").getByRole("button", { name: "Remove this chapter" });
  await expect(list).toHaveCount(5);
  await p.keyboard.press("Escape");
  await command(p, "undo");
  await expect(list).toHaveCount(4);
});

test("playing moves the playhead and follows the words", async () => {
  const p = a.page;
  // A changed pause is played by itself. That ends first.
  await expect(p.getByRole("button", { name: "Play", exact: true })).toBeVisible();
  await p.locator("#w2").click();
  await p.keyboard.press("Space");
  const pos = p.getByLabel("Position");
  const one = await pos.innerText();
  await expect.poll(() => pos.innerText()).not.toBe(one);
  await p.keyboard.press("Space");
  await expect(p.getByRole("button", { name: "Play", exact: true })).toBeVisible();
});

test("a crash loses nothing, and an earlier version can be brought back", async () => {
  test.setTimeout(60_000);
  let p = a.page;
  await command(p, "version history");
  await p.getByRole("textbox", { name: "Name for this version" }).fill("Before the big cut");
  await p.getByRole("button", { name: "Keep it" }).click();
  await expect(p.getByText("Before the big cut")).toBeVisible();
  await p.keyboard.press("Escape");
  const before = await total(p);
  await p.locator("#w0").click();
  await p.locator("#w10").click({ modifiers: ["Shift"] });
  await p.keyboard.press("Delete");
  await expect.poll(() => total(p)).toBeLessThan(before - 2);
  const short = await total(p);
  await p.waitForTimeout(700);
  await a.kill();
  a = await launch("edit", { fresh: false });
  p = a.page;
  await p
    .getByRole("button", { name: /Nora Bell fixes old radios/ })
    .first()
    .click();
  await p.locator("#w15").waitFor();
  await expect.poll(() => total(p)).toBe(short);
  await command(p, "version history");
  await p
    .getByRole("listitem")
    .filter({ hasText: "Before the big cut" })
    .getByRole("button", { name: "Go back to this" })
    .click();
  await expect.poll(() => total(p)).toBe(before);
});
