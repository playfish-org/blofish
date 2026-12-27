// web/tests/tv-remote.spec.ts
// Blofish: https://playfish.org
// Copyright (c) 2026 Michael Mattsson <michael@playfish.org>. All rights reserved.
//
// Playwright tests of Blofish with a TV remote, on the dev server's sample data.

import { expect, test, type Page } from "@playwright/test";

/*
 * Blofish in its Android TV app: the arrow keys, OK and Back, as the app sends them. The remote
 * moves the focus by where things are on the screen (libfish's lib/remote.ts), so a change to the
 * layout can quietly make something unreachable: these walk the menu and pages with the keys.
 */

/** Signed in (the sample data's admin), in the TV app (its bridge stubbed), with GitHub's releases. */
async function start(page: Page, opts: { releases?: { tag_name: string; body?: string; assets: { name: string }[] }[] } = {}) {
  await page.request.post("/api/auth/login", { data: { username: "blofish", password: "eyes" } });
  await page.addInitScript(() => {
    const w = window as unknown as Record<string, unknown>;
    w.BlofishTV = {
      changeServer() {
        w.changed = ((w.changed as number) ?? 0) + 1;
      },
      keepAwake() {},
      appVersion: () => "0.1.0",
      installUpdate() {
        w.installed = ((w.installed as number) ?? 0) + 1;
      },
    };
  });
  await page.route("https://api.github.com/**", (route) =>
    route.fulfill({ json: (opts.releases ?? []).map((r) => ({ draft: false, prerelease: false, body: "", ...r })), headers: { "access-control-allow-origin": "*" } }),
  );
}

/** What has the focus: a short name, and whether it's in the menu. */
async function focused(page: Page): Promise<{ name: string; inMenu: boolean }> {
  return page.evaluate(() => {
    const el = document.activeElement as HTMLElement | null;
    if (!el || el === document.body) return { name: "(nothing)", inMenu: false };
    const text = (el.getAttribute("aria-label") ?? el.textContent ?? "").trim().replace(/\s+/g, " ");
    return { name: `${el.tagName.toLowerCase()}:${text.slice(0, 40)}`, inMenu: !!el.closest(".sidebar") };
  });
}

test("the TV layout and the remote are on in the TV app", async ({ page }) => {
  await start(page);
  await page.goto("/discover");
  await expect(page.locator("html")).toHaveClass(/\btv\b/);
  await expect(page.locator("html")).toHaveClass(/\bremote\b/);
  // Something on the page has the focus to start from.
  await expect.poll(async () => (await focused(page)).name).not.toBe("(nothing)");
  expect((await focused(page)).inMenu).toBe(false);
});

test("Left opens the menu; Down reaches every entry, About and Sign out; Right goes back to the page", async ({ page }) => {
  await start(page);
  await page.goto("/discover");
  await expect.poll(async () => (await focused(page)).name).not.toBe("(nothing)");
  const onPage = (await focused(page)).name;
  for (let i = 0; i < 8 && !(await focused(page)).inMenu; i++) await page.keyboard.press("ArrowLeft");
  expect((await focused(page)).inMenu).toBe(true);
  expect((await focused(page)).name).toContain("Discover");
  // Up to the first entry, then down through all of them.
  for (let i = 0; i < 20; i++) await page.keyboard.press("ArrowUp");
  const seen: string[] = [(await focused(page)).name];
  for (let i = 0; i < 40; i++) {
    await page.keyboard.press("ArrowDown");
    const now = (await focused(page)).name;
    if (now === seen[seen.length - 1]) break;
    seen.push(now);
  }
  const entries = await page.locator(".sidebar .nav-link").evaluateAll((els) => els.map((e) => (e.textContent ?? "").trim().replace(/\s+/g, " ").slice(0, 40)));
  for (const e of entries) expect(seen.some((s) => s.includes(e))).toBe(true);
  expect(seen.some((s) => s.includes("About Blofish"))).toBe(true);
  expect(seen.some((s) => s.includes("Sign out"))).toBe(true);
  await page.keyboard.press("ArrowRight");
  expect((await focused(page)).inMenu).toBe(false);
  expect((await focused(page)).name).toBe(onPage);
});

test("a library from the menu: the focus moves onto it, and OK on a film opens it", async ({ page }) => {
  await start(page);
  await page.goto("/discover");
  await expect.poll(async () => (await focused(page)).name).not.toBe("(nothing)");
  for (let i = 0; i < 8 && !(await focused(page)).inMenu; i++) await page.keyboard.press("ArrowLeft");
  const movies = page.locator(".sidebar .nav-link", { hasText: "Movies" }).first();
  await movies.focus();
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/\/movies$/);
  await expect.poll(async () => (await focused(page)).inMenu).toBe(false);
  await expect(page.locator('a[href="/movies/9"], tr[tabindex]').first()).toBeVisible();
  // Down until a film (a card or a row) has the focus, then OK.
  for (let i = 0; i < 12; i++) {
    const isFilm = await page.evaluate(() => {
      const el = document.activeElement;
      return !!el && (el.matches("tr[tabindex]") || /^\/movies\/\d+$/.test(el.getAttribute("href") ?? ""));
    });
    if (isFilm) break;
    await page.keyboard.press("ArrowDown");
  }
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/\/movies\/\d+$/);
  // Back to the list.
  await page.keyboard.press("Backspace");
  await expect(page).toHaveURL(/\/movies$/);
});

test("About in the TV app: the versions, Change Blofish's address, and a newer TV app to install", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("fish.update.skipped", JSON.stringify(["tv:0.2.0"])));
  await start(page, { releases: [{ tag_name: "blofish-tv-0.2.0", body: "Better on a TV.", assets: [{ name: "blofish-tv-0.2.0.apk" }] }] });
  await page.goto("/discover");
  // (In the menu's foot, shown once the menu opens.)
  await expect.poll(async () => (await focused(page)).name).not.toBe("(nothing)");
  for (let i = 0; i < 8 && !(await focused(page)).inMenu; i++) await page.keyboard.press("ArrowLeft");
  await page.getByRole("button", { name: "About Blofish" }).click();
  const about = page.getByRole("dialog", { name: "Blofish" });
  await expect(about.getByText("Android TV app 0.1.0")).toBeVisible();
  await expect(about.getByRole("status")).toContainText("Blofish for Android TV 0.2.0 is available");
  await about.getByRole("button", { name: "Change Blofish's address…" }).click();
  await expect.poll(() => page.evaluate(() => (window as unknown as { changed?: number }).changed)).toBe(1);
  await expect(about.getByRole("button", { name: "Update" })).toBeVisible();
  await about.getByRole("button", { name: "Update" }).focus();
  await page.keyboard.press("Enter");
  await expect.poll(() => page.evaluate(() => (window as unknown as { installed?: number }).installed)).toBe(1);
  await expect(about).toHaveCount(0);
});

test("at start-up, a newer TV app asks once; No thanks isn't asked again", async ({ page }) => {
  await start(page, { releases: [{ tag_name: "blofish-tv-0.2.0", assets: [{ name: "blofish-tv-0.2.0.apk" }] }] });
  await page.goto("/discover");
  const ask = page.getByRole("dialog", { name: "Blofish" });
  await expect(ask.getByRole("button", { name: "Update" })).toBeFocused();
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("Enter");
  await expect(ask).toHaveCount(0);
  await page.reload();
  await page.waitForTimeout(2500);
  await expect(page.locator(".about")).toHaveCount(0);
});

test("Back at Discover opens the menu; Back in the menu closes the app", async ({ page }) => {
  await start(page);
  await page.goto("/discover");
  await expect.poll(async () => (await focused(page)).name).not.toBe("(nothing)");
  expect(await page.evaluate(() => (window as unknown as { fishBack: () => boolean }).fishBack())).toBe(true);
  await expect.poll(async () => (await focused(page)).inMenu).toBe(true);
  expect(await page.evaluate(() => (window as unknown as { fishBack: () => boolean }).fishBack())).toBe(false);
});
