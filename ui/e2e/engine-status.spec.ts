import type { EngineStatus } from "../src/protocol/generated/EngineStatus";
import { devHook, expect, test, VIEWPORTS } from "./support";

const STDERR = ["jarvis-engine: serving", "jarvis-engine: the store /data/store.json is unreadable: expected value at line 1 column 1"];

/** Each engine state the shell relays, with the banner's headline. */
const BANNERS: { status: EngineStatus; headline: string }[] = [
  { status: { state: "starting", message: null, stderrTail: [] }, headline: "Starting the engine…" },
  {
    status: { state: "restarting", message: "the engine exited with code 1; restarting", stderrTail: [] },
    headline: "The engine stopped; restarting…",
  },
  {
    status: { state: "out-of-date", message: "the shell speaks protocol 1, the engine 2", stderrTail: [] },
    headline: "Engine out of date",
  },
];

for (const viewport of VIEWPORTS) {
  test.describe(`${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height } });

    for (const { status, headline } of BANNERS) {
      test(`the ${status.state} banner`, async ({ page, hud }) => {
        await hud.open("working");
        await devHook(page, "emitStatus", status);

        const banner = page.getByTestId("engine-status");
        await expect(banner).toHaveAttribute("data-state", status.state);
        await expect(banner).toContainText(headline);
        if (status.message) {
          await expect(banner).toContainText(status.message);
        }
        await expect(banner.locator("[data-action='engine-restart']")).toHaveCount(0);
        // The HUD stays under the banner.
        await expect(page.getByTestId("hive")).toBeVisible();
      });
    }

    test("the stopped banner shows the stderr tail, and Restart brings the engine back", async ({ page, hud }) => {
      await hud.open("working");
      await devHook(page, "emitStatus", { state: "stopped", message: STDERR[1] ?? null, stderrTail: STDERR });

      const banner = page.getByTestId("engine-status");
      await expect(banner).toHaveAttribute("data-state", "stopped");
      await expect(banner).toContainText("Engine stopped");
      await expect(banner.getByTestId("engine-stderr")).toHaveText(STDERR.join("\n"));

      // The stand-in shell's Restart starts a new fake engine, which reports starting, then ready.
      await banner.locator("[data-action='engine-restart']").click();
      await expect(banner).toHaveCount(0);
      await expect(page.getByTestId("question-acme-demo-101-1")).toBeVisible();
    });
  });
}
