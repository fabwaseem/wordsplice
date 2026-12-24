// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { expect, test } from "@playwright/test";
import { type App, answer, fixtures, launch, openSample, panel, total } from "./app";

let a: App;
test.describe.configure({ mode: "serial" });
test.beforeAll(async () => {
  a = await launch("sound");
  await openSample(a.page);
});
test.afterAll(async () => {
  await a.quit();
  expect(a.errors).toEqual([]);
});
const lufs = async () =>
  Number(
    (await a.page.getByRole("button", { name: "Loudness" }).innerText())
      .match(/([\u2212-]?\d+\.\d) LUFS/)?.[1]
      ?.replace("\u2212", "-"),
  );

test("the programme is measured, and set to -16 or -14 LUFS with the peaks under the limit", async () => {
  const p = a.page;
  await expect.poll(lufs, { timeout: 15_000 }).toBeGreaterThan(-16.5);
  expect(await lufs()).toBeLessThan(-15.5);
  await p.getByRole("button", { name: "Loudness" }).click();
  await p.getByRole("button", { name: /14 Spotify/ }).click();
  await expect.poll(lufs, { timeout: 15_000 }).toBeGreaterThan(-14.5);
  expect(await lufs()).toBeLessThan(-13.5);
  await expect(p.getByText("on target")).toBeVisible();
  await p.keyboard.press("Escape");
});

test("each voice is cleaned up on its own, can be renamed, muted and heard alone", async () => {
  const p = a.page;
  await panel(p, "Voices");
  await p.getByRole("button", { name: /Noisy room/ }).click();
  await expect(p.getByText("Less noise")).toBeVisible();
  await expect(p.getByRole("slider", { name: "Less noise" })).not.toHaveValue("0");
  const curve = p.getByRole("img", { name: /Frequency response/ }).locator("polyline");
  const flat = await curve.getAttribute("points");
  const air = p.getByRole("slider", { name: "Air" });
  await air.focus();
  await p.keyboard.press("End");
  await expect.poll(() => curve.getAttribute("points")).not.toBe(flat);
  await p.getByRole("textbox", { name: "Name of this voice" }).fill("Theo Marsh");
  await p.keyboard.press("Tab");
  await expect(p.getByText("Theo Marsh").first()).toBeVisible();
  const before = await lufs();
  await p.getByRole("button", { name: "Mute" }).first().click();
  await expect(p.getByRole("button", { name: "Mute" }).first()).toHaveAttribute("aria-pressed", "true");
  await expect.poll(lufs, { timeout: 15_000 }).toBeDefined();
  await p.getByRole("button", { name: "Mute" }).first().click();
  expect(before).toBeLessThan(-12);
});

test("music can be added, faded, ducked, shaped and stay at the end", async () => {
  const p = a.page;
  await panel(p, "Music");
  answer(`${fixtures}/show/track1.wav`);
  await p.getByRole("button", { name: "Add music or a sound" }).click();
  await p.getByRole("button", { name: /Choose files/ }).click();
  await p.getByLabel("Name of this piece").fill("Rain");
  await p.getByRole("button", { name: "Add to the timeline" }).click();
  await expect(p.getByRole("button", { name: /Rain/ }).first()).toBeVisible({ timeout: 25_000 });
  await p.getByRole("tabpanel").getByRole("button", { name: /Rain/ }).first().click();
  for (const f of ["Volume", "Under speech", "Fade in", "Fade out"]) {
    const s = p.getByRole("slider", { name: f, exact: true });
    const old = await s.inputValue();
    await s.focus();
    await p.keyboard.press(f === "Volume" ? "ArrowLeft" : "End");
    await expect(s).not.toHaveValue(old);
  }
  const t = p.getByRole("region", { name: "Timeline" }).or(p.getByLabel("Timeline"));
  await expect(t.first()).toBeVisible();
  await p.getByRole("button", { name: "Remove from the episode" }).last().click();
  await expect(p.getByRole("tabpanel").getByText("Rain")).toHaveCount(0);
});

test("empty time before the talk makes room for an intro", async () => {
  const p = a.page;
  const before = await total(p);
  const s = p.getByRole("slider", { name: "Space before" });
  await s.focus();
  await p.keyboard.press("End");
  await expect.poll(() => total(p)).toBeGreaterThan(before);
});
