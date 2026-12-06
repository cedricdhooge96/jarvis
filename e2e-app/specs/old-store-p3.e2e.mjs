import { readFileSync } from "node:fs";
import { join } from "node:path";

import { OLD_STORE_P3_CAUSE, OLD_STORE_P3_WORKER } from "../scenarios.mjs";
import { batchOf, bgStarts, claudeLog, closeSettings, openRepository, openSettings, readStore as store, waitForItem, waitInPage, waitUntil } from "../support.mjs";

/**
 * User-flow P4 Task 19, the store migration (the plan's migration table): `fixtures/stores/schema-8-flows.json`, a store
 * P3's build left, opens at schema 12. Its Setup's step-shaped rows, its `repoSettings` doc's settings, the hand-off text
 * and the skill override are one taken `flows` doc of acme/demo, so each moved value shows SET HERE in the Flows tab;
 * the Feature Item acme-demo-17 runs on with its Worker gh-17 (no new start); the hand-off Item acme-demo-20 is blocked
 * "hand-off is now Research" and its cause Agent is stopped.
 */

const REPO = "acme/demo";

/** The step card of `key` in the shown Flows tab: its summary and whether it carries a SET HERE chip. */
function stepCard(key) {
  return browser.execute((step) => {
    const card = document.querySelector(`[data-part='flows-tab'] [data-step-card='${step}']`);
    return card === null ? null : { text: card.textContent, setHere: card.querySelector("[data-part='this-repo']") !== null };
  }, key);
}

describe("an old store in the app: a schema-8 store opens with its moved values in the Flows tab, its Feature Item running, its hand-off Item blocked", () => {
  it("opens at schema 12 with batch run open and one migrated flows doc of acme/demo", async () => {
    await waitUntil(() => store().schema === 12 && batchOf("run")?.state === "open", { timeout: 30_000, message: "the store at schema 12 with batch run open" });
    const docs = Object.entries(store().inbox).filter(([, doc]) => doc.kind === "flows" && doc.repo === REPO);
    expect(docs.map(([id]) => id)).toEqual(["migrated-flows-acme--demo"]);
    expect(store().skills).toBeUndefined();
    // No moved row is left in the Setup's docs.
    for (const doc of Object.values(store().inbox).filter((each) => each.kind === "repoSetup")) {
      for (const row of ["mergeMethod", "mergeAsk", "planWhen", "cherryPick", "design", "handOff", "instructions", "review"]) {
        expect(Object.hasOwn(doc.rows ?? {}, row)).toBe(false);
      }
    }
  });

  it("shows each moved value SET HERE in acme/demo's Flows tab", async () => {
    await openSettings("repositories");
    await openRepository(REPO, "flows");
    await $("[data-flow-tab='feature']").click();
    await waitInPage(() => document.querySelector("[data-part='flows-tab'] [data-step-card='merge']") !== null, [], { message: "Feature's steps" });

    // The Setup's rows: plan always, the design system, Your instructions, the review, the merge method and ask, the cherry-pick.
    const expected = {
      plan: "Every Item gets a plan",
      design: "Design proposals from acme-ui.",
      review: "1 reviewer; 1 fix rounds.",
      merge: "after approvals and green checks",
      afterMerge: "cherry-pick by Release",
      // The repoSettings doc's conflict way.
      follow: "conflicts by rebase",
    };
    for (const [key, words] of Object.entries(expected)) {
      const card = await stepCard(key);
      expect(card?.text ?? "").toContain(words);
      expect(card.setHere).toBe(true);
    }
    expect((await stepCard("merge")).text).toMatch(/rebase/i);
    // The hand-off text is Research's R1 Your instructions.
    await $("[data-flow-tab='research']").click();
    const investigate = await waitUntil(() => stepCard("investigate"), { message: "Research's R1" });
    expect(investigate.setHere).toBe(true);
    await closeSettings();
  });

  it("runs acme-demo-17 on: its Worker gh-17 is the same session, working, on Feature, with no new start", async () => {
    const seen = claudeLog().filter(({ argv }) => argv[1] === "agents").length;
    await waitUntil(() => claudeLog().filter(({ argv }) => argv[1] === "agents").length > seen + 1, { timeout: 60_000, message: "two reads of the agents list" });
    const item = store().hud.items["acme-demo-17"];
    expect(item).toMatchObject({ flow: "feature", step: "implement" });
    expect(item.worker.state).toBe("working");
    expect(item.track).toBeUndefined();
    expect(bgStarts(OLD_STORE_P3_WORKER)).toHaveLength(1);
  });

  it("blocks acme-demo-20 'hand-off is now Research', on Research, and stops its cause Agent", async () => {
    const item = await waitForItem("acme-demo-20", (found) => found.class === "blocked", { message: "acme-demo-20 blocked" });
    expect(item).toMatchObject({ flow: "research", next: "hand-off is now Research" });
    // A Worker's turn end stops its own session too (bounded resources, Task 12): only the cause Agent's id counts.
    const causeIds = JSON.parse(readFileSync(join(process.env.JARVIS_E2E_CLAUDE_CONFIG, "fake-agents.json"), "utf8"))
      .filter((row) => row.name === OLD_STORE_P3_CAUSE)
      .map((row) => row.id);
    expect(causeIds).not.toEqual([]);
    await waitUntil(() => claudeLog().some(({ argv }) => argv[1] === "stop" && causeIds.includes(argv[2])), { timeout: 60_000, message: "the cause Agent stopped" });
    expect(bgStarts(OLD_STORE_P3_CAUSE)).toHaveLength(1);
    await expect($("[data-testid='hex-acme-demo-20']")).toBeDisplayed();
  });
});
