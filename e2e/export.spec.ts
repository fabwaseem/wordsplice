// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { expect, type Page, test } from "@playwright/test";
import {
  type App,
  clearDialogs,
  command,
  dialogs,
  launch,
  made,
  openSample,
  panel,
  saved,
  total,
} from "./app";

/** ffmpeg is an outside witness: the app itself neither has it nor needs it. */
const probe = (f: string) => {
  const r = spawnSync(
    "ffprobe",
    ["-v", "error", "-show_format", "-show_streams", "-show_chapters", "-of", "json", f],
    { encoding: "utf8" },
  );
  return JSON.parse(r.stdout) as {
    format: { duration: string; tags?: Record<string, string> };
    streams: {
      codec_name: string;
      codec_type: string;
      channels?: number;
      width?: number;
      height?: number;
      duration: string;
    }[];
    chapters: { start_time: string; tags: { title: string } }[];
  };
};
const loudness = (f: string) => {
  const r = spawnSync(
    "ffmpeg",
    ["-hide_banner", "-nostats", "-i", f, "-af", "ebur128=peak=true", "-f", "null", "-"],
    { encoding: "utf8" },
  );
  const end = r.stderr.slice(r.stderr.lastIndexOf("Summary"));
  return {
    i: Number(end.match(/I:\s+(-?[\d.]+) LUFS/)?.[1]),
    peak: Number(end.match(/Peak:\s+(-?[\d.]+) dBFS/)?.[1]),
  };
};
const name = "Nora Bell fixes old radios";
let a: App;
let long = 0;
test.describe.configure({ mode: "serial" });
test.beforeAll(async () => {
  clearDialogs();
  a = await launch("export");
  await openSample(a.page);
  await panel(a.page, "Tidy");
  await a.page.getByRole("button", { name: "Apply 20" }).click();
  await a.page.waitForTimeout(500);
  long = await total(a.page);
});
test.afterAll(async () => {
  await a.quit();
  clearDialogs();
  expect(a.errors).toEqual([]);
});
const pick = async (p: Page, what: string, option: string) => {
  await p.getByRole("combobox", { name: what }).click();
  await p
    .getByRole("option")
    .filter({ hasText: new RegExp(`^${option.replace(/[()]/g, "\\$&")}`) })
    .click();
};
const done = (p: Page) =>
  expect(
    p
      .getByRole("button", { name: "Show the file" })
      .or(p.getByRole("button", { name: /Show/ }).filter({ hasText: /file|folder/i }))
      .first(),
  ).toBeVisible({ timeout: 30_000 });

for (const [label, ext, codec] of [
  ["WAV, 16-bit", "wav", "pcm_s16le"],
  ["FLAC", "flac", "flac"],
  ["MP3", "mp3", "mp3"],
  ["M4A (AAC)", "m4a", "aac"],
] as const)
  test(`${label} has the right length and loudness when ffmpeg measures it`, async () => {
    const p = a.page;
    await p.keyboard.press("Control+e");
    await p.getByRole("button", { name: "Audio only" }).click();
    await pick(p, "Format", label);
    await p.getByRole("button", { name: "Export the audio" }).click();
    const f = resolve(dialogs, `${name}.${ext}`);
    await expect.poll(() => existsSync(f), { timeout: 30_000 }).toBe(true);
    await done(p);
    const x = probe(f);
    expect(x.streams.find((s) => s.codec_type === "audio")?.codec_name).toBe(codec);
    expect(Math.abs(Number(x.format.duration) - long)).toBeLessThan(1.2);
    const l = loudness(f);
    console.log(label, l, x.format.duration, "chapters", x.chapters.length);
    expect(Math.abs(l.i + 16)).toBeLessThan(0.35);
    // Lossy formats may overshoot the limit a little when they are decoded.
    expect(l.peak).toBeLessThan(ext === "mp3" || ext === "m4a" ? -0.3 : -0.9);
    if (ext === "mp3") {
      expect(x.chapters.map((c) => c.tags.title)).toEqual([
        "Welcome",
        "The radio in the kitchen",
        "What to fix first",
        "Next week",
      ]);
      expect(x.format.tags?.title).toBe(name);
    }
  });

test("one folder holds the audio and every chosen text", async () => {
  const p = a.page;
  await p.keyboard.press("Control+e");
  await p.getByRole("button", { name: "Export the folder" }).click();
  const dir = resolve(dialogs, name);
  await expect.poll(() => made(dir).length, { timeout: 30_000 }).toBe(5);
  console.log(made(dir));
});

test("the texts follow the edit, not the recording", async () => {
  const p = a.page;
  await p.keyboard.press("Control+e");
  await p.getByRole("button", { name: "Text files" }).click();
  const rows = p.getByRole("button", { name: /^Save / });
  expect(await rows.count()).toBe(7);
  for (let i = 0; i < 7; i++) {
    const n = made().length;
    await rows.nth(i).click();
    await expect.poll(() => made().length).toBeGreaterThan(n);
  }
  await p.keyboard.press("Escape");
  const srt = saved(made().find((f) => f.endsWith(".srt")) ?? "x.srt").toString();
  expect(srt).toMatch(/^1\r?\n00:00:\d\d,\d{3} --> 00:00:/);
  expect(srt).not.toMatch(/\bum\b/i);
  const last = [...srt.matchAll(/--> 00:(\d\d):(\d\d)/g)].at(-1);
  expect(Number(last?.[1]) * 60 + Number(last?.[2])).toBeLessThanOrEqual(long + 1);
  expect(saved(made().find((f) => f.endsWith(".vtt")) ?? "x.vtt").toString()).toMatch(/^WEBVTT/);
  const json = JSON.parse(saved(made().find((f) => f.endsWith(".json")) ?? "x").toString());
  expect(json.chapters).toHaveLength(4);
});

test("an audiogram is a playable video with sound", async () => {
  const p = a.page;
  await p.locator("#w0").click();
  await p.locator("#w10").click({ modifiers: ["Shift"] });
  await command(p, "audiogram");
  await expect(p.getByRole("img", { name: "Preview of the clip" })).toBeVisible();
  await p.getByRole("button", { name: "Tall" }).click();
  await p.getByRole("button", { name: "Export the video" }).click();
  await expect.poll(() => made().some((f) => f.endsWith(".mp4")), { timeout: 35_000 }).toBe(true);
  await done(p);
  const f = made().find((x) => x.endsWith(".mp4")) ?? "";
  const x = probe(resolve(dialogs, f));
  const v = x.streams.find((s) => s.codec_type === "video");
  expect([v?.codec_name, (v?.height ?? 0) > (v?.width ?? 0)]).toEqual(["h264", true]);
  expect(x.streams.some((s) => s.codec_name === "aac")).toBe(true);
  console.log("clip", x.format.duration, v?.width, v?.height);
});
