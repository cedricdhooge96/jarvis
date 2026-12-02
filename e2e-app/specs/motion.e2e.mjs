import { readFileSync } from "node:fs";
import { MOTION_STEP_MS } from "../scenarios.mjs";
import { hud, playSequence, readStore, recordCellLooks, takeCellLooks, waitUntil } from "../support.mjs";

/** How long a cell holds `is-arriving`: `ARRIVE_MS` as ui/src/store/motion.ts declares it, read so the two never drift. */
const ARRIVE_MS = Number(/export const ARRIVE_MS = (\d+);/.exec(readFileSync(new URL("../../ui/src/store/motion.ts", import.meta.url), "utf8"))?.[1]);
if (!(ARRIVE_MS > 0)) {
  throw new Error("ARRIVE_MS not found in ui/src/store/motion.ts");
}

/**
 * acme-demo-102's cell through `fixtures/sequences/motion.json`: `<data-word>` or `<data-word>/<data-sub>`, each
 * change once (board 0.1): its wait with its Tier (RATED, board 4.5), its start before it lands (no job id yet), its
 * Worker building, its PR while the checks run, its QA plan, its PR with no wait read, its MERGE? ask, and its merge.
 */
const STORY = ["TODO/RATED", "STARTING", "WORKING/BUILDING", "PR · CI", "QA", "PR · CI", "MERGE?", "MERGED"];
const MERGED = "MERGED";

/** The sequence's MERGE? card on acme-demo-102 (its step before the merge). */
const MERGE_CARD = "question-merge-acme-demo-102-9b1e7d2a4c6f";

/** The merge green of board 0.1 (`--color-state-merge`, `#5be39a`), as WebKitGTK computes it. */
const MERGE_GREEN = "rgb(91, 227, 154)";

/** The looks recorded until `merges` of them are MERGED, the last one included. */
async function looksUntilMerged(merges) {
  const seen = [];
  await waitUntil(
    async () => {
      seen.push(...(await takeCellLooks()));
      return seen.at(-1) === MERGED && seen.filter((look) => look === MERGED).length === merges;
    },
    { timeout: 20 * MOTION_STEP_MS + 20_000, message: `acme-demo-102 merged; seen ${JSON.stringify(seen)}` },
  );
  return seen;
}

/**
 * Watches acme-demo-102's cell in the page, at each change of the DOM: as the cell first says MERGE? it presses the
 * cell (the column shows the selected Item's cards), then notes its MERGE? card once shown (its top border's colour
 * and its head); and when the MERGED cell first carries `is-arriving` and first loses it (`performance.now()`, ms).
 * A step lasts {@link MOTION_STEP_MS}, too short to poll from the spec.
 */
function watchTheMerge() {
  return browser.execute(
    (id, cardId) => {
      const watched = { pressed: false, card: null, arrivedAt: null, settledAt: null };
      window.__e2eMerge = watched;
      const note = () => {
        const cell = document.querySelector(`[data-testid='hex-${id}']`)?.parentElement;
        const word = cell?.getAttribute("data-word");
        const card = document.querySelector(`[data-testid='${cardId}']`);
        if (word === "MERGE?" && !watched.pressed) {
          watched.pressed = true;
          // A DOM `.click()` inside the observer, not a WebDriver click: the MERGE? state lasts one step
          // (MOTION_STEP_MS, a second here), and a round trip through the driver could miss it. It is a test-only seam, not
          // a real pointer: what it proves is the card the selection shows, read on the next lines, not the press.
          document.querySelector(`[data-testid='hex-${id}']`).click();
        }
        if (word === "MERGE?" && card && watched.card === null) {
          watched.card = { border: getComputedStyle(card).borderTopColor, head: card.firstElementChild?.textContent ?? "" };
        }
        if (word === "MERGED" && cell.classList.contains("is-arriving") && watched.arrivedAt === null) {
          watched.arrivedAt = performance.now();
        }
        if (watched.arrivedAt !== null && watched.settledAt === null && !cell?.classList.contains("is-arriving")) {
          watched.settledAt = performance.now();
        }
      };
      new MutationObserver(note).observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["data-word", "data-sub", "class"] });
      note();
    },
    "acme-demo-102",
    MERGE_CARD,
  );
}

describe("the debug shell's sequence, played with no Run (item 6)", () => {
  it("seeds the starting state and moves acme-demo-102's cell through a start, a review, a QA plan, MERGE? and a merge", async () => {
    await hud();
    await recordCellLooks("acme-demo-102");
    await watchTheMerge();

    expect(await playSequence()).toBeNull();
    expect(await playSequence()).toBe("a sequence is playing");

    expect(await looksUntilMerged(1)).toEqual(STORY);
    // While the cell said MERGE?, its card wore the merge green and its head began with MERGE?.
    const card = await browser.execute(() => window.__e2eMerge.card);
    expect(card?.border).toBe(MERGE_GREEN);
    expect(card?.head.startsWith("MERGE?")).toBe(true);
    // The cell that turned MERGED plays its check's sweep once: `is-arriving` comes, stays its hold (ARRIVE_MS, 800 ms,
    // pinned by ui/src/store/motion.test.ts with a fake timer) and goes. The spec proves it plays once in the real app,
    // not the exact time: a timer never fires early, so the hold is a floor, and a loaded runner's render may land
    // seconds late (a 2 s cap failed twice on busy runners, 2026-12-01 and -02), so the ceiling is a stuck class's.
    await waitUntil(() => browser.execute(() => window.__e2eMerge.settledAt !== null), { timeout: 10_000, message: "is-arriving gone from the MERGED cell" });
    const { arrivedAt, settledAt } = await browser.execute(() => window.__e2eMerge);
    expect(arrivedAt).not.toBeNull();
    expect(settledAt - arrivedAt).toBeGreaterThanOrEqual(ARRIVE_MS);
    // The merge step answers the MERGE? card; the last step the Question that arrived on acme-demo-107 meanwhile.
    await expect($(`[data-testid='${MERGE_CARD}']`)).not.toBeExisting();
    await waitUntil(() => readStore().hud.questions?.["acme-demo-107-1"] === undefined, { timeout: 10 * MOTION_STEP_MS, message: "the Question on acme-demo-107 answered" });
  });

  it("plays again over its own end, from the start", async () => {
    await recordCellLooks("acme-demo-102");
    // The first play ends once its last step's reply landed: a play refused as still playing is
    // tried until it is taken.
    await waitUntil(async () => (await playSequence()) === null, { timeout: 10_000, message: "a second play taken" });
    expect(await looksUntilMerged(2)).toEqual([MERGED, ...STORY]);
  });
});
