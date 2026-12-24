// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { expect, type Page, test } from "@playwright/test";
import { answer, clearDialogs, command, fixtures, launch, made, openSample, panel } from "./app";

const axe = readFileSync(createRequire(import.meta.url).resolve("axe-core/axe.min.js"), "utf8");
test.afterAll(clearDialogs);

/** The WCAG 2.2 A and AA rules that a program can check. */
async function check(page: Page, screen: string) {
  // Colours are read after fades have ended.
  await page.waitForTimeout(260);
  if (!(await page.evaluate(() => "axe" in window))) await page.evaluate(axe);
  const found = await page.evaluate(async () => {
    const a = (window as unknown as { axe: { run: (c: unknown, o: unknown) => Promise<unknown> } }).axe;
    const r = (await a.run(document, {
      runOnly: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"],
    })) as {
      violations: { id: string; impact: string; nodes: { html: string; failureSummary: string }[] }[];
      passes: unknown[];
    };
    return { bad: r.violations, passes: r.passes.length };
  });
  console.log(`${screen}: ${found.passes} rules passed, ${found.bad.length} failed`);
  expect
    .soft(
      found.bad.flatMap((v) =>
        v.nodes
          .slice(0, 3)
          .map((n) => `${v.id}: ${n.html.slice(0, 150)}\n  ${n.failureSummary.slice(0, 260)}`),
      ),
      screen,
    )
    .toEqual([]);
}

for (const theme of ["Light", "Dark"] as const)
  test(`every main screen meets the automated accessibility rules in ${theme.toLowerCase()}`, async () => {
    test.setTimeout(100_000);
    const a = await launch(`access-${theme}`);
    const p = a.page;
    await p.keyboard.press("Control+,");
    await p.getByRole("button", { name: theme, exact: true }).click();
    for (const t of ["General", "Transcription", "Your data", "About"]) {
      await p.getByRole("tab", { name: t }).click();
      await check(p, `Settings, ${t}`);
    }
    await p.keyboard.press("Escape");
    await check(p, "First screen");
    await openSample(p);
    await panel(p, "Tidy");
    await p.getByRole("button", { name: "Apply 20" }).waitFor();
    await check(p, "Tidy");
    await p.getByRole("button", { name: "What to look for" }).click();
    await check(p, "Tidy, rules");
    await p.getByRole("button", { name: /^Found/ }).click();
    await p.getByRole("button", { name: "Apply 20" }).click();
    await p.keyboard.press("x");
    await panel(p, "Joins");
    await check(p, "Joins, with cut words shown");
    await p.keyboard.press("F8");
    await check(p, "Listening through");
    await p.keyboard.press("Escape");
    for (const t of ["Voices", "Notes"]) {
      await panel(p, t);
      await check(p, t);
    }
    await panel(p, "Music");
    await p
      .getByRole("tabpanel")
      .getByRole("button", { name: /Opening/ })
      .first()
      .click();
    await check(p, "Music");
    await p.locator("#w3").dblclick();
    await check(p, "Word editor");
    await p.keyboard.press("Escape");
    await p.keyboard.press("Control+h");
    await p.keyboard.type("radio");
    await check(p, "Find");
    await p.keyboard.press("Escape");
    await p.keyboard.press("Control+e");
    await check(p, "Export");
    await p.keyboard.press("Escape");
    await p.locator("#w20").click();
    for (const c of [
      "audiogram",
      "version history",
      "next episode",
      "speech models",
      "keyboard short",
      "record",
    ]) {
      await command(p, c);
      await p.getByRole("dialog").waitFor();
      await check(p, c);
      await p.keyboard.press("Escape");
    }
    await p.keyboard.press("Control+k");
    await check(p, "Palette");
    await p.keyboard.press("Escape");
    answer(`${fixtures}/show/track0.wav`);
    await p.keyboard.press("Control+i");
    await p.getByRole("button", { name: /Choose files/ }).click();
    await p.getByLabel("Who is speaking?").waitFor();
    await check(p, "Import");
    await p.keyboard.press("Escape");
    await a.quit();
    expect(a.errors).toEqual([]);
  });

test("a whole episode is finished without a mouse", async () => {
  test.setTimeout(80_000);
  const a = await launch("keys");
  const p = a.page;
  const now = () =>
    p.evaluate(() => {
      const e = document.activeElement as HTMLElement;
      // The tape shows its ring on the pane around it.
      const ring = [e, e.closest(".overflow-y-auto")].map((x) => x && getComputedStyle(x));
      return {
        name: e.getAttribute("aria-label") ?? e.textContent?.trim().slice(0, 40) ?? "",
        seen:
          e === document.body || ring.some((s) => s && (s.outlineStyle !== "none" || s.boxShadow !== "none")),
      };
    });
  const passed: string[] = [];
  const tabTo = async (name: RegExp) => {
    for (let i = 0; i < 60; i++) {
      await p.keyboard.press("Tab");
      const f = await now();
      passed.push(`${f.name}${f.seen ? "" : " (no visible focus)"}`);
      if (name.test(f.name)) return;
    }
    throw new Error(`${name} was not reached: ${passed.slice(-60).join(" | ")}`);
  };
  await tabTo(/Open the sample episode/);
  await p.keyboard.press("Enter");
  await p.locator("#w5").waitFor({ timeout: 20_000 });
  await p.keyboard.press("Control+2");
  await p.getByRole("button", { name: /^Apply \d/ }).waitFor();
  await tabTo(/^What to look for/);
  await p.keyboard.press("Control+Enter");
  await expect(p.getByText("on target")).toBeVisible({ timeout: 15_000 });
  await p.keyboard.press("F8");
  for (let i = 0; i < 40 && !(await p.getByText("No join stands out").isVisible()); i++) {
    await p.keyboard.press("Enter");
    await p.waitForTimeout(150);
  }
  await expect(p.getByText("No join stands out")).toBeVisible();
  await p.keyboard.press("Control+e");
  await expect(p.getByRole("dialog")).toBeVisible();
  // A dialog keeps the focus, and gives it back.
  for (let i = 0; i < 40; i++) await p.keyboard.press("Tab");
  expect(await p.evaluate(() => !!document.activeElement?.closest('[role="dialog"]'))).toBe(true);
  await p.keyboard.press("Escape");
  await expect(p.getByRole("dialog")).toHaveCount(0);
  expect((await now()).name).not.toBe("");
  await p.keyboard.press("Control+e");
  await tabTo(/^Export the folder/);
  await p.keyboard.press("Enter");
  await p
    .getByRole("button", { name: /Show/ })
    .filter({ hasText: /file|folder/i })
    .first()
    .waitFor({ timeout: 30_000 });
  expect(made().length).toBeGreaterThan(0);
  expect(passed.filter((x) => x.includes("no visible focus"))).toEqual([]);
  await a.quit();
  clearDialogs();
  expect(a.errors).toEqual([]);
});
