import { expect, FIXTURES, test, VIEWPORTS } from "./support";

/** Every Question kind has its card (Plan B Task 8). */
const CARD_KINDS = new Set(["choice", "confirm", "text", "permission", "plan", "qa", "review"]);

for (const viewport of VIEWPORTS) {
  test.describe(`${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height } });

    // User-flow P3 Task 11: no start screen; every fixture is the main screen, its state word from the workspace.
    for (const name of FIXTURES) {
      test(`${name} renders the hive, the reactor and its cards`, async ({ page, hud }) => {
        const fixture = await hud.open(name);
        const { hud: state } = fixture;

        await expect(page.locator("[data-hud]")).toHaveAttribute("data-view", "main");
        const working = Object.values(state.items).some((item) => item?.worker?.state === "working");
        await expect(page.locator("[data-hud]")).toHaveAttribute("data-state", state.workspace.paused ? "paused" : working ? "working" : "waiting");
        for (const action of ["add-work", "new-batch", "pause"]) {
          await expect(page.getByTestId(action), action).toBeVisible();
        }
        await expect(page.getByTestId("hive")).toBeVisible();
        await expect(page.getByTestId("reactor")).toBeVisible();
        await expect(page.locator("[data-part=counts]")).toBeVisible();
        // An Item a closed batch keeps (it ended) is out of the hive (P3 Task 6, Ruling R16), and so is a review item that
        // is not taken over (board R.0: its words are on its desk row); every other Item has its hex.
        const outOfHive = (id: string) => {
          const item = state.items[id];
          const batch = item?.batch;
          const review = item?.requestedReview;
          return (batch !== undefined && state.workspace.batches[batch]?.state === "closed") || (review !== undefined && review.takenOver === undefined);
        };
        for (const id of Object.keys(state.items)) {
          await expect(page.getByTestId(`hex-${id}`), `the hex of ${id}`).toHaveCount(outOfHive(id) ? 0 : 1);
        }
        // The column shows the selected Item's cards and those of no Item: select each Item that has open
        // Questions in turn.
        const cardsByItem = new Map<string, string[]>();
        const looseCards: string[] = [];
        const reviewCards: string[] = [];
        for (const [id, question] of Object.entries(state.questions)) {
          if (question?.kind === "review") {
            reviewCards.push(id);
            continue;
          }
          if (question === undefined || !CARD_KINDS.has(question.kind)) {
            continue;
          }
          if (question.item === null || !(question.item in state.items)) {
            looseCards.push(id);
          } else {
            cardsByItem.set(question.item, [...(cardsByItem.get(question.item) ?? []), id]);
          }
        }
        const kinds = Object.values(state.questions).filter((question) => question !== undefined).map(({ kind }) => kind);
        // Every kind has its card: the loop below checks each of them.
        expect(kinds.filter((kind) => CARD_KINDS.has(kind))).toEqual(kinds);
        expect([...cardsByItem.values()].flat().length + looseCards.length + reviewCards.length).toBe(kinds.length);
        for (const [item, cards] of cardsByItem.size > 0 ? cardsByItem : new Map([[null, []]])) {
          if (item !== null) {
            await page.getByTestId(`hex-${item}`).click();
          }
          for (const id of [...cards, ...looseCards]) {
            await expect(page.getByTestId(`question-${id}`), `the card of ${id}`).toBeVisible();
          }
          await expect(page.locator("[data-testid^='question-']")).toHaveCount(cards.length + looseCards.length);
        }
        // The Review cards (board R.5) show under the Reviews chip only, one at a time: the focus queue's head.
        if (reviewCards.length > 0) {
          await page.locator("[data-part=batch-chips]").getByRole("radio", { name: /^Reviews/ }).click();
          await expect(page.locator("[data-testid^='question-review-']")).toHaveCount(1);
        }
        // A ready engine shows no banner.
        await expect(page.getByTestId("engine-status")).toHaveCount(0);
      });
    }
  });
}
