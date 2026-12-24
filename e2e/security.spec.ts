// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { existsSync, readdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { crc32 } from "node:zlib";
import { expect, test } from "@playwright/test";
import { answer, clearDialogs, dialogs, fixtures, launch, openSample } from "./app";

test.afterAll(clearDialogs);

/** A zip file with the given names, stored as they are. */
function zip(files: Record<string, Buffer>) {
  const parts: Buffer[] = [];
  const list: Buffer[] = [];
  let at = 0;
  for (const [name, data] of Object.entries(files)) {
    const n = Buffer.from(name);
    const h = Buffer.alloc(30);
    h.writeUInt32LE(0x04034b50, 0);
    h.writeUInt16LE(20, 4);
    h.writeUInt32LE(crc32(data), 14);
    h.writeUInt32LE(data.length, 18);
    h.writeUInt32LE(data.length, 22);
    h.writeUInt16LE(n.length, 26);
    const c = Buffer.alloc(46);
    c.writeUInt32LE(0x02014b50, 0);
    c.writeUInt16LE(20, 4);
    c.writeUInt16LE(20, 6);
    h.copy(c, 16, 14, 28);
    c.writeUInt16LE(n.length, 28);
    c.writeUInt32LE(at, 42);
    parts.push(h, n, data);
    list.push(c, n);
    at += 30 + n.length + data.length;
  }
  const dir = Buffer.concat(list);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(Object.keys(files).length, 8);
  end.writeUInt16LE(Object.keys(files).length, 10);
  end.writeUInt32LE(dir.length, 12);
  end.writeUInt32LE(at, 16);
  return Buffer.concat([...parts, dir, end]);
}
const profile = { floor: -60, hum: 0 };
const project = (id: string, frames: number) =>
  Buffer.from(
    JSON.stringify({
      format: 1,
      name: "<img src=x onerror=alert(1)>",
      doc: {},
      takes: [],
      words: [],
      sources: [{ id, name: "x", kind: "voice", channels: 1, frames, toneFrom: 0, toneLen: 0, profile }],
    }),
  );

test("hostile project files end as a plain message and leave nothing behind", async () => {
  const a = await launch("security");
  const p = a.page;
  const outside = resolve(fixtures, "data/evil.wav");
  const bad = {
    "traversal.wordsplice": zip({
      "project.json": project("../../../evil", 10),
      "audio/../../../evil.wav": Buffer.from("x"),
    }),
    "larger.wordsplice": zip({ "project.json": project("a", 10), "audio/a.wav": Buffer.alloc(5_000_000) }),
    "text.wordsplice": Buffer.from("not a zip"),
    "empty.wordsplice": zip({ "project.json": Buffer.from("[]") }),
  };
  await p.locator("main").waitFor();
  for (const [name, data] of Object.entries(bad)) {
    const f = resolve(dialogs, name);
    writeFileSync(f, data);
    answer(f);
    await p.keyboard.press("Control+o");
    const said = p.getByRole("alert").filter({ hasText: "not a project file" });
    await expect(said, name).toBeVisible({ timeout: 10_000 });
    await said.getByRole("button", { name: "Dismiss" }).click();
    await expect(said).toHaveCount(0);
  }
  expect(existsSync(outside)).toBe(false);
  expect(readdirSync(resolve(a.data, "projects"))).toEqual([]);
  await a.quit();
  expect(a.errors).toEqual([]);
});

test("words, names and titles are shown as text, never run", async () => {
  const a = await launch("inject");
  const p = a.page;
  await openSample(p);
  const evil = '<img src=x onerror="window.hit=1">';
  await p.locator("#w3").dblclick();
  await p.getByRole("textbox", { name: "Word", exact: true }).fill(evil);
  await p.keyboard.press("Enter");
  await expect(p.locator("#w3")).toHaveText(evil);
  await p.getByRole("textbox", { name: "Project name" }).fill(evil);
  await p.keyboard.press("Enter");
  await p.waitForTimeout(400);
  expect(await p.evaluate(() => "hit" in window)).toBe(false);
  await a.quit();
  expect(a.errors).toEqual([]);
});

test("the page can call Wordsplice's own commands and nothing else", async () => {
  const a = await launch("reach");
  const said = await a.page.evaluate(async () => {
    const t = (
      window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string, a?: unknown) => Promise<unknown> } }
    ).__TAURI_INTERNALS__;
    const out: Record<string, string> = {};
    for (const [c, x] of [
      ["plugin:opener|open_url", { url: "https://example.com" }],
      ["plugin:opener|open_path", { path: "C:\\" }],
      ["plugin:dialog|open", { options: {} }],
      ["plugin:updater|check", {}],
      ["plugin:event|emit", { event: "x" }],
      ["open_project", { id: "../../secret" }],
      ["show_file", { path: "C:\\Windows\\System32\\cmd.exe" }],
      [
        "import_media",
        {
          project: "x",
          plan: {
            items: [{ token: "C:\\x.wav", name: "x", side: null }],
            together: true,
            music: false,
            after: null,
            atMs: 0,
          },
        },
      ],
    ] as [string, unknown][])
      out[c] = await t.invoke(c, x).then(
        () => "ALLOWED",
        (e) => (typeof e === "string" ? e : JSON.stringify(e)).slice(0, 90),
      );
    return out;
  });
  console.log(said);
  for (const [c, r] of Object.entries(said)) expect(r, c).not.toBe("ALLOWED");
  await a.quit();
});
