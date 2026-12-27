// web/playwright.config.ts
// Blofish: https://playfish.org
// Copyright (c) 2026 Michael Mattsson <michael@playfish.org>. All rights reserved.
//
// Playwright settings for the browser tests of Blofish's web app (on its sample data).

import { defineConfig } from "@playwright/test";

// Blofish with a TV remote, against the dev server's sample data (npm run dev:mock), so no
// Blofish server is needed:  npm test
export default defineConfig({
  testDir: "tests",
  fullyParallel: false,
  workers: 1,
  reporter: "list",
  use: {
    baseURL: "http://localhost:5176",
    // What the Android TV app looks like: its web view's size and the user agent it adds to.
    viewport: { width: 960, height: 540 },
    deviceScaleFactor: 2,
    colorScheme: "dark",
    userAgent: "Mozilla/5.0 (Linux; Android 14; SmartTV) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36 BlofishTV/0.1.0",
  },
  webServer: {
    command: "npm run dev:mock -- --port 5176 --strictPort",
    url: "http://localhost:5176",
    reuseExistingServer: true,
    // The page's build, for the About (a server with another one has a newer Blofish).
    env: { FISH_BUILD: "test-build" },
  },
});
