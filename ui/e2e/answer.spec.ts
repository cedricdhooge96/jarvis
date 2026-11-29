import type { InboxEntry } from "../src/protocol/generated/InboxEntry";
import { expect, test, VIEWPORTS } from "./support";

for (const viewport of VIEWPORTS) {
  test(`a choice click sends the answer and folds the card into its row (${viewport.name})`, async ({ page, hud }) => {
    await page.setViewportSize({ width: viewport.width, height: viewport.height });
    await hud.open("working");
    const card = page.getByTestId("question-acme-demo-101-1");
    await expect(card).toBeVisible();

    await card.locator("[data-action='answer'][data-option='0']").click();

    await expect(card).toHaveCount(0);
    const row = page.getByTestId("row-acme-demo-101-1");
    await expect(row).toBeVisible();
    await expect(row).toContainText("Answered");
    await expect(row).toContainText("demo-101");
  });
}

// From the start screen's spec (`run.spec.ts`, gone with the start screen in user-flow P3 Task 11).
test("I need to clarify leaves the Question waiting for you; an option then answers it", async ({ page, hud }) => {
  /** The fake engine's inbox: the docs the HUD wrote, which the HUD itself never shows. */
  const inbox = () => page.evaluate(() => window.__jarvisDev?.inbox() ?? ([] as InboxEntry[]));
  await hud.open("working");
  const card = page.getByTestId("question-acme-demo-101-1");
  const field = card.getByRole("textbox", { name: "Free answer" });
  await field.fill("Which table do you mean?");

  await card.locator("[data-action=clarify]").click();

  await expect(card.locator("[data-status=waiting]")).toHaveText("waiting for you");
  await expect(field).toHaveValue("");
  await expect(page.getByTestId("row-acme-demo-101-1")).toHaveCount(0);
  await expect.poll(async () => (await inbox()).filter((doc) => doc.kind === "answer")).toEqual([
    expect.objectContaining({ question: "acme-demo-101-1", answer: "Which table do you mean?", clarify: true, attachments: [] }),
  ]);

  const option = card.locator("[data-action=answer][data-option='0']");
  await expect(option).toBeEnabled();
  await option.click();

  await expect(card).toHaveCount(0);
  await expect(page.getByTestId("row-acme-demo-101-1")).toContainText("Answered");
});
