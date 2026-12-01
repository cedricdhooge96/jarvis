import { LOCAL_HOST } from "../scenarios.mjs";
import { closeAndNewBatch, closeBatch, closeSettings, fakeScenario, iterationOf, liveBatch, ME, newBatch, openHost, openSettings, readStore as store, recordLiveNotices, takeLiveNotices, waitUntil } from "../support.mjs";

/**
 * The word each Item's hex shows on the recorded acme board (`fixtures/github/project-acme-7-*`,
 * the engine's `run_start` snapshot), in the store's order, once its Items are rated and the Run waits at the gate:
 * its Class's word, except acme-demo-13, whose open "Continue #13?" confirm shows QUESTION, acme-demo-17, whose
 * rating (`fixtures/claude/acme-demo-17.json`) asks two Questions, and the Items the open start card lists, which show
 * START? (board 0.1): acme-demo-19 and acme-api-5, and the In Progress cards acme-demo-22 and acme-demo-20 (`resume`,
 * a row of their own since Ruling R37; the card says they resume on the user's message). The count of rated Items
 * stays five: a `resume` Item is rated as before. The umbrella acme-demo-18 has no hex: it leads a territory (below).
 */
const BOARD = {
  "acme-demo-19": "START?",
  "acme-demo-22": "START?",
  "acme-demo-20": "START?",
  "acme-demo-17": "QUESTION",
  "acme-api-5": "START?",
  "acme-demo-10": "MERGED",
  "acme-demo-15": "BLOCKED",
  "acme-demo-11": "MERGED",
  "acme-demo-16": "CHAINED",
  "acme-demo-13": "QUESTION",
  "acme-demo-21": "BLOCKED",
  "acme-demo-24": "BLOCKED",
  "acme-demo-12": "SKIPPED",
  "draft-Sketch-the-onboardin": "BLOCKED",
  // No priority dispatches last (improvements item 14): this draft row has none, so the engine's
  // `run_start` snapshot puts it after the rows of its Class rank that have one.
  "draft-Export-the-report-as": "BLOCKED",
};

/**
 * The umbrella acme-demo-18 is the parent of acme-demo-16 and acme-demo-17 (`fixtures/github/issues-acme-demo.graphql.json`),
 * both hexes of the hive: since issue #45 (design U1) it leads their territory, a tab over their ground that names the
 * epic (`#18 · <its title>`, then its counts), and has no cell of its own. Each territory's tab, by its umbrella, with
 * its name and title.
 */
const TERRITORIES = { "acme-demo-18": "#18 · Audit trail" };

/** The store's Items in its order: the board's hexes, with the umbrella that leads a territory between #13 and #21. */
const ITEMS = Object.keys(BOARD).flatMap((id) => (id === "acme-demo-21" ? ["acme-demo-18", id] : [id]));

/** The local host's clone roots, by repository (`wdio.conf.mjs`). */
const CLONE_ROOTS = JSON.parse(process.env.JARVIS_E2E_CLONE_ROOTS ?? "{}");

/**
 * Each hex's word by Item: the first part of its accessible name (`WORD, id, title`). Only the
 * hive's hexes: the "Open questions on" names select an Item too.
 */
function hexWords() {
  return browser.execute(() =>
    Object.fromEntries(
      [...document.querySelectorAll("[data-testid^='hex-'][data-action='select'][data-item]")].map((hex) => [hex.dataset.item, hex.getAttribute("aria-label").split(",")[0]]),
    ),
  );
}

/** Each territory's tab (`Territory.Tab`, `tab-<umbrella>`) by its umbrella: its name and title, the first two parts of its accessible name. */
function tabWords() {
  return browser.execute(() =>
    Object.fromEntries(
      [...document.querySelectorAll("[data-testid^='tab-'][data-action='select'][data-item]")].map((tab) => [
        tab.dataset.item,
        tab.getAttribute("aria-label").split(" · ").slice(0, 2).join(" · "),
      ]),
    ),
  );
}

/** `words` as a string that does not depend on key order. */
function sorted(words) {
  return JSON.stringify(Object.entries(words).sort(([a], [b]) => a.localeCompare(b)));
}

/** Waits until the hive shows the hexes `words` and the territories' tabs `tabs` (issue #45), no other. */
async function expectHexWords(words, tabs = TERRITORIES) {
  const shows = async () => sorted(await hexWords()) === sorted(words) && sorted(await tabWords()) === sorted(tabs);
  await waitUntil(shows, { message: `the hexes ${JSON.stringify(words)} and the tabs ${JSON.stringify(tabs)}` }).catch(async (error) => {
    throw new Error(`${error.message}; the hexes are ${JSON.stringify(await hexWords())}, the tabs ${JSON.stringify(await tabWords())}`);
  });
}

/** The first batch: project acme/7, two agents at once, waiting at its start card. */
function startProjectBatch() {
  return newBatch(iterationOf("acme/7"));
}

/** Closes the batch (its Close, a `batchSettings` doc) and starts the next over project acme/7. */
function closeAndStartProjectBatch() {
  return closeAndNewBatch(iterationOf("acme/7"));
}

/** The local host's row in Settings' Hosts section. */
function localHost() {
  return $(`[data-part='hosts'] [data-host='${LOCAL_HOST}']`);
}

describe("the app against the fake GitHub: project acme/7, the local host's clones, a rate limit", () => {
  it("starts a batch over project acme/7; the hive shows the recorded board's Items with their classes; the batch rates them and waits at its start card", async () => {
    await startProjectBatch();

    await expectHexWords(BOARD);
    const { items } = store().hud;
    expect(Object.keys(items)).toEqual(ITEMS);
    expect(items["acme-demo-18"].class).toBe("umbrella");
    expect(Object.values(items).filter((item) => item.tier)).toHaveLength(5);
    // Since user-flow P4 an Item has a flow, not a track: few files, named, is Feature's (D4).
    expect(items["acme-demo-17"]).toMatchObject({ tier: "c2/high", flow: "feature" });
    expect(items["acme-demo-17"].track).toBeUndefined();
  });

  it("shows This machine in Settings, connected, gh logged in, with its two clones", async () => {
    await openSettings("hosts");
    await openHost(LOCAL_HOST);
    const host = await localHost();
    // The state shows in capitals: WebDriver's text is the rendered one. The kind shows once, on the machine card's
    // head, by its system (P5 Task 8, P5-R25): the old host card's own chip is gone.
    await expect($(`[data-part='hosts'] [data-machine='${LOCAL_HOST}']`)).toHaveText(new RegExp(`${LOCAL_HOST}\\s*·\\s*Linux`, "i"));
    await expect(host.$("[data-part='host-state']")).toHaveText(/^connected$/i);
    await expect(host.$("[data-part='clones-found']")).toHaveText(/^2 clones found$/i);
    // The GitHub login is the machine card's tool row now (board 3.9), above the host card.
    await expect($(`[data-part='hosts'] [data-machine='${LOCAL_HOST}']`)).toHaveText(expect.stringContaining(ME));
    const roots = await browser.execute(
      (name) => [...document.querySelectorAll(`[data-host='${name}'] [data-part='clone-root'] input`)].map((input) => input.value),
      LOCAL_HOST,
    );
    expect(roots).toEqual(Object.values(CLONE_ROOTS));
    await closeSettings();
  });

  it("shows GitHub rate-limited once while a secondary limit holds the read back, and drops it after the retry", async () => {
    await closeBatch();
    await recordLiveNotices();
    await takeLiveNotices();
    await fakeScenario({ control: "nextSecondaryLimit", retryAfter: 5 });

    await startProjectBatch();

    const notices = (await takeLiveNotices()).filter((text) => text !== "");
    expect(notices).toHaveLength(1);
    expect(notices[0]).toMatch(/^GitHub rate-limited until \d\d:\d\d$/);
    await expect($("[data-testid='live-notice']")).not.toBeExisting();
    // The Run's repositories (user-flow P1 Task 6: no profile names any more).
    expect([...liveBatch().repos].sort()).toEqual(["acme/api", "acme/demo"]);
    await expectHexWords(BOARD);
  });

  it("drops acme/api's clone folder in Settings; in the next Run acme-api-5 waits for its clone, whose failed clone holds it with Try again (P5-R38, P5-R39)", async () => {
    await openSettings("hosts");
    await openHost(LOCAL_HOST);
    const apiRoot = CLONE_ROOTS["acme/api"];
    await (await localHost()).$(`[aria-label="Remove the clone folder ${apiRoot} of ${LOCAL_HOST}"]`).click();
    // The engine's commit first, then its rescan's count: a click that never reached the engine
    // fails here, by name, not on the count the old scan still shows.
    await waitUntil(() => JSON.stringify(store().hosts[0].settings.cloneRoots) === JSON.stringify([CLONE_ROOTS["acme/demo"]]), {
      message: "the one clone root in store.json",
    });
    await expect((await localHost()).$("[data-part='clones-found']")).toHaveText(/^1 clone found$/i);
    await closeSettings();

    await closeAndStartProjectBatch();

    // P5-R38: no machine holds acme/api: the Item is `todo`, waits for its clone (its start card row waits too), and
    // its line names the machine the Tie All clones on; no hint of a clone folder. The e2e fence
    // (`GIT_ALLOW_PROTOCOL=file`) fails that clone, so P5-R39 holds the Item with git's reason and Try again.
    await expectHexWords(BOARD);
    await waitUntil(() => /^clone failed on This machine: /.test(store().hud.items["acme-api-5"]?.next ?? ""), { message: "acme-api-5 says its clone failed" });
    expect(store().hud.items["acme-api-5"]).toMatchObject({ class: "todo" });
    // The words match while the hexes still flip (`cell-flip`, 300 ms); a click during the
    // three-dimensional turn can miss the hex, so it waits for the hex to stand still.
    const hex = $("[data-testid='hex-acme-api-5']");
    await hex.waitForStable();
    await hex.click();
    await expect($(".panel-status")).toHaveText(expect.stringContaining("clone failed on This machine"));
    await expect($(".panel-status [aria-label='Try again on This machine']")).toBeDisplayed();
  });
});
