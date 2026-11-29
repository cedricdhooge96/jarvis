import { expect, openSettings, test } from "./support";

test("adding a clone folder goes through hosts.set and comes back in the snapshot", async ({ page, hud }) => {
  // The machine card's rows and the Add SSH machine step are pinned in MachinesSection.test.tsx.
  await hud.open("empty");
  await openSettings(page, "hosts");
  const local = page.locator('[data-part=hosts] [data-host="This machine"]');

  await local.getByRole("textbox", { name: "New clone folder for This machine" }).fill("/home/reviewer-a/code");
  await local.getByRole("button", { name: "Add a clone folder to This machine" }).click();
  const roots = local.locator("[data-part=clone-root] input");
  await expect(roots).toHaveCount(2);
  await expect(roots.nth(0)).toHaveValue("/home/reviewer-a/Repositories");
  await expect(roots.nth(1)).toHaveValue("/home/reviewer-a/code");
  await expect(page.locator("[data-part=host-reasons]")).toHaveCount(0);
});

test("a limited github shows the notice", async ({ page, hud }) => {
  await hud.open("working");
  await expect(page.getByTestId("live-notice")).toHaveCount(0);

  await page.evaluate(() => window.__jarvisDev?.setGithub({ state: "limited", resource: "graphql", until: "2026-10-30T10:30:00.000Z" }));

  await expect(page.getByTestId("live-notice")).toHaveText("GitHub rate-limited until 10:30");
});

test("an unreachable host shows the notice only while the run waits for it", async ({ page, hud }) => {
  await hud.open("working");

  await page.evaluate(() =>
    window.__jarvisDev?.setHostState("This machine", { type: "unreachable", since: "2026-10-30T09:55:00.000Z", reason: "the helper exited" }),
  );
  // Settings shows the fact landed; the banner stays quiet, as no Run waits for the host.
  await openSettings(page, "hosts");
  const local = page.locator('[data-part=hosts] [data-host="This machine"]');
  await expect(local.locator("[data-part=host-state]")).toHaveText(/^machine down since 09:55$/);
  await expect(local.locator("[data-part=host-reason]")).toHaveText("the helper exited");
  await expect(page.getByTestId("live-notice")).toHaveCount(0);

  await page.evaluate(() => window.__jarvisDev?.setHostAwaited("This machine", true));

  await expect(page.getByTestId("live-notice")).toHaveText("Machine This machine is down since 09:55");
});
