import { mkdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { expect, test } from "./support";
import { askedAgain, checkAndSave, openHud } from "./sweep";

/*
 * A Question asked again because the engine did not take its answer (`askedAgain`'s state): the card quotes the
 * refused answer, cut to one line of 120 characters, under its title, at a desktop's size and a phone's. Each passes
 * the sweep's checks (`sweep.ts`) and is saved as `test-results/asked-again/<state>.png` (ignored).
 */

const SHOTS = fileURLToPath(new URL("../test-results/asked-again/", import.meta.url));

test.beforeAll(() => {
  mkdirSync(SHOTS, { recursive: true });
});

const SIZES = [
  { name: "desktop", use: { viewport: { width: 1440, height: 900 } } },
  { name: "phone", use: { viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true } },
] as const;

for (const size of SIZES) {
  test.describe(size.name, () => {
    test.use(size.use);

    test("a Question asked again says which answer was not taken, and why", async ({ page }) => {
      await openHud(page, "working");
      const card = await askedAgain(page);
      const note = card.getByText(/^Your answer "thefrontendteam.*…" was not taken: not a GitHub login$/);
      await expect(note).toBeVisible();
      // The long word breaks inside the card.
      const [noteBox, cardBox] = await Promise.all([note.boundingBox(), card.boundingBox()]);
      expect(noteBox!.x + noteBox!.width).toBeLessThanOrEqual(cardBox!.x + cardBox!.width);
      await card.scrollIntoViewIfNeeded();
      await checkAndSave(page, `card-asked-again-${size.name}`, `${SHOTS}card-asked-again-${size.name}.png`, { part: card });
    });
  });
}
