import { readFileSync } from "node:fs";
import { expect, test as base, type Page } from "@playwright/test";
import type { DevHook } from "../src/dev";
import type { Fixture } from "../src/protocol/generated/Fixture";

export const FIXTURES = ["working", "stopped", "paused", "working-quiet", "empty", "agent-none", "agent-hot", "agent-reset", "starting", "parity", "reviews"] as const;

export type FixtureName = (typeof FIXTURES)[number];

/** The two layouts the HUD has: the three-column one and the one-column one. */
export const VIEWPORTS = [
  { name: "wide", width: 1440, height: 900 },
  { name: "narrow", width: 390, height: 844 },
] as const;

/** `fixtures/<name>.json`, as the page loads it. */
export function readFixture(name: FixtureName): Fixture {
  return JSON.parse(readFileSync(new URL(`../../fixtures/${name}.json`, import.meta.url), "utf8")) as Fixture;
}

export type Hud = {
  /**
   * Opens `?fixture=<name>` with the page's clock pinned to the fixture's `now`, once the HUD shows. A phone's hive is
   * open, as a viewer who opened it before left it (`jarvisHud.hiveOpen`); `{ hiveFolded: true }` opens the page as a
   * fresh one, its hive folded under its head (board 7.6).
   */
  open(name: FixtureName, options?: { hiveFolded?: boolean }): Promise<Fixture>;
};

/** Where a phone keeps its viewer's fold of the hive (`HIVE_OPEN_KEY` in `src/components/Hive.tsx`). */
const HIVE_OPEN_KEY = "jarvisHud.hiveOpen";

/**
 * Makes the page's next loads open a phone's hive, as a viewer who opened it before left it (board 7.6 folds it on a
 * fresh page), so a spec at the phone's width reaches its cells. Every opener here calls it unless told otherwise.
 */
export async function seedHiveOpen(page: Page): Promise<void> {
  await page.addInitScript((key) => window.localStorage.setItem(key, "true"), HIVE_OPEN_KEY);
}

/**
// The fixture callback is named `provide`, not Playwright's usual `use`, which React's hook lint reads as a hook.
/**
 * `hud` opens a fixture page, and every test fails on a console error or warning, or an
 * uncaught exception, that the page raised. The fixtures' callback is `provide`, not
 * Playwright's usual `use`, which React's hook lint would read as a hook.
 */
export const test = base.extend<{ hud: Hud; consoleProblems: string[] }>({
  consoleProblems: [
    async ({ page }, provide) => {
      const problems: string[] = [];
      page.on("console", (message) => {
        if (message.type() === "error" || message.type() === "warning") {
          problems.push(`${message.type()}: ${message.text()}`);
        }
      });
      page.on("pageerror", (error) => problems.push(`pageerror: ${error.message}`));
      await provide(problems);
      expect(problems, "console errors and warnings").toEqual([]);
    },
    { auto: true },
  ],
  hud: async ({ page }, provide) => {
    await provide({
      async open(name, { hiveFolded = false } = {}) {
        const fixture = readFixture(name);
        await page.clock.setFixedTime(fixture.now);
        if (!hiveFolded) {
          await seedHiveOpen(page);
        }
        await page.goto(`/?fixture=${name}`);
        await expect(page.locator("[data-hud]")).toBeVisible();
        await page.waitForFunction(() => window.__jarvisDev !== undefined);
        return fixture;
      },
    });
  },
});

export { expect };

/** Calls `window.__jarvisDev[method](arg)` in the page (`ui/src/dev.ts`). */
export async function devHook<M extends keyof DevHook>(page: Page, method: M, arg: Parameters<DevHook[M]>[0]): Promise<void> {
  await page.evaluate(
    ([name, value]) => {
      const hook = window.__jarvisDev;
      if (!hook) {
        throw new Error("no window.__jarvisDev: not a ?fixture= page in Vite dev");
      }
      (hook[name] as (value: unknown) => void)(value);
    },
    [method, arg] as const,
  );
}

/** Settings' sections by their row's id (`model/settings/sections.ts`), and Changed from default. */
export type SettingsSection = "limits" | "repositories" | "myDefaults" | "hosts" | "remote" | "about" | "quit" | "changed";

/**
 * Opens Settings from the header and presses `section`'s row: the rail's beside the section at the
 * wide breakpoint, the phone's list below it. The section is required: Settings shows one at a time.
 */
export async function openSettings(page: Page, section: SettingsSection): Promise<void> {
  await page.getByTestId("settings").click();
  await expect(page.locator("[data-part=settings-dialog]")).toBeVisible();
  await openSection(page, section);
}

/** In an open Settings, presses `section`'s row; on the phone a section stands in for the list, so Back first. */
export async function openSection(page: Page, section: SettingsSection): Promise<void> {
  const dialog = page.locator("[data-part=settings-dialog]");
  const back = dialog.locator("[data-action=back-to-sections]");
  if ((await back.count()) > 0) {
    await back.click();
  }
  await dialog.locator(`[data-action=open-section][data-section=${section}]`).click();
}

/** Closes Settings with its Close button, and waits until the `<dialog>` is closed. */
export async function closeSettings(page: Page): Promise<void> {
  const dialog = page.locator("[data-part=settings-dialog]");
  await dialog.locator("[data-action=close-dialog]").click();
  await expect(dialog).toBeHidden();
}
