// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { defineConfig } from "@playwright/test";

/** Drives the real app through WebView2's debugging port, one window at a time. */
export default defineConfig({
  testDir: "e2e",
  workers: 1,
  timeout: 40_000,
  expect: { timeout: 8000 },
  reporter: "list",
  outputDir: ".fixtures/results",
});
