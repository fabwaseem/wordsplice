// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { type ChildProcess, spawn, spawnSync } from "node:child_process";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { basename, resolve } from "node:path";
import { type Browser, chromium, type Page } from "@playwright/test";

export const root = resolve(import.meta.dirname, "..");
export const fixtures = resolve(root, ".fixtures");
export const dialogs = resolve(fixtures, "dialogs");
/** EMBEDDED=1 tests the page as shipped, with its security policy. EXE names another program file. */
const exe = process.env.EXE ?? resolve(root, "src-tauri/target/debug/wordsplice.exe");
const home = process.env.EMBEDDED ? "http://tauri.localhost" : "http://localhost:1443";
const CDP = "http://127.0.0.1:9343";
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

export interface App {
  page: Page;
  data: string;
  pid: number;
  errors: string[];
  /** Ends the process at once, as a crash or power cut would. */
  kill: () => Promise<void>;
  /** Closes the window as a person would, then waits for the app to end. */
  quit: () => Promise<void>;
}

/** Starts the app with fixture sound, its own data folder and scripted dialogs. */
export async function launch(
  name: string,
  opt: { fresh?: boolean; env?: Record<string, string> } = {},
): Promise<App> {
  const data = resolve(fixtures, "data", name);
  const webview = resolve(fixtures, "webview", name);
  if (opt.fresh !== false)
    for (const d of [data, webview])
      rmSync(d, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });
  mkdirSync(data, { recursive: true });
  mkdirSync(dialogs, { recursive: true });
  const child: ChildProcess = spawn(exe, [], {
    stdio: "ignore",
    env: {
      ...process.env,
      WORDSPLICE_DATA_DIR: data,
      WORDSPLICE_FIXTURE_DIR: resolve(fixtures, "show"),
      WORDSPLICE_DIALOG_DIR: dialogs,
      WORDSPLICE_QUIET: "1",
      WEBVIEW2_USER_DATA_FOLDER: webview,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--remote-debugging-port=9343",
      ...opt.env,
    },
  });
  let browser: Browser | null = null;
  const end = Date.now() + 45_000;
  while (!browser) {
    if (child.exitCode !== null) throw new Error(`The app ended with code ${child.exitCode}`);
    if (Date.now() > end) throw new Error("The app did not open its debugging port");
    browser = await chromium.connectOverCDP(CDP).catch(() => null);
    if (!browser) await wait(200);
  }
  let page: Page | undefined;
  while (!page) {
    if (Date.now() > end) throw new Error("The window did not load");
    page = browser
      .contexts()
      .flatMap((c) => c.pages())
      .find((p) => p.url().startsWith(home));
    if (!page) await wait(50);
  }
  page.setDefaultTimeout(6000);
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.waitForSelector("[data-ready]", { timeout: 20_000 });
  const kill = async () => {
    if (child.exitCode === null && child.pid) {
      const gone = new Promise((r) => child.once("exit", r));
      // Only this process and its own children.
      spawnSync("taskkill", ["/PID", String(child.pid), "/T", "/F"]);
      await gone;
    }
    // Saying goodbye to a browser that is gone can take a minute.
    await Promise.race([browser?.close().catch(() => {}), wait(800)]);
    for (let i = 0; i < 60; i++) {
      const up = await fetch(`${CDP}/json/version`).then(
        () => true,
        () => false,
      );
      if (!up) break;
      await wait(100);
    }
  };
  const quit = async () => {
    const gone = new Promise<boolean>((r) => child.once("exit", () => r(true)));
    await page
      ?.getByRole("banner")
      .getByRole("button", { name: "Close" })
      .click()
      .catch(() => {});
    const ended = await Promise.race([gone, wait(12_000).then(() => false)]);
    await kill();
    if (!ended) throw new Error("The app did not end after its window was closed");
  };
  return { page, data, pid: child.pid ?? 0, errors, kill, quit };
}

/** Answers the next "open file" dialog. */
export const answer = (...paths: string[]) => writeFileSync(resolve(dialogs, "open.txt"), paths.join("\n"));
export const clearDialogs = () => rmSync(dialogs, { recursive: true, force: true });
export function saved(name: string): Buffer {
  const p = resolve(dialogs, name);
  if (!existsSync(p)) throw new Error(`${name} was not saved. There is: ${readdirSync(dialogs).join(", ")}`);
  return readFileSync(p);
}
/** Finished files. The app writes "x.part" first and moves it into place. */
export const made = (dir = dialogs) =>
  existsSync(dir) ? readdirSync(dir).filter((f) => !/\.part\b/.test(f) && f !== "open.txt") : [];
export const model = resolve(fixtures, "models/ggml-base.en-q5_1.bin");

/** Puts a speech model where the app looks for it, so nothing is downloaded. */
export function giveModel(name: string) {
  const dir = resolve(fixtures, "data", name, "models");
  mkdirSync(dir, { recursive: true });
  copyFileSync(model, resolve(dir, basename(model)));
}
export async function openSample(page: Page) {
  await page.getByRole("button", { name: "Open the sample episode" }).click();
  await page.locator("#w5").waitFor({ timeout: 30_000 });
  await page.getByText(/^of 1:/).waitFor();
}
/** Runs a command by its name, as a person would with Ctrl+K. */
export async function command(page: Page, name: string) {
  await page.keyboard.press("Control+k");
  await page.getByRole("combobox", { name: "Command or project" }).fill(name);
  await page.getByRole("option").first().waitFor();
  await page.keyboard.press("Enter");
  await page.getByRole("combobox", { name: "Command or project" }).waitFor({ state: "detached" });
  await page.waitForTimeout(60);
}
export const total = async (page: Page) => {
  const [, m, s] = (await page.getByText(/^of \d/).innerText()).match(/(\d+):(\d+)/) as RegExpMatchArray;
  return Number(m) * 60 + Number(s);
};
export const tape = (page: Page) => page.getByRole("listbox", { name: "Transcript" });
export const panel = (page: Page, name: string) => page.getByRole("tab", { name }).click();
