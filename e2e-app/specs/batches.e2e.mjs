import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { BATCHES_CHECK_LOG, BATCHES_MACHINE_AGENTS } from "../scenarios.mjs";
import {
  answer,
  approve,
  batchOf,
  bgStarts,
  cardItems,
  fakeScenario,
  history,
  looseStartCard,
  pressStart,
  readStore as store,
  resumes,
  select,
  typeOver,
  waitForGate,
  waitForItem,
  waitInPage,
  waitUntil,
} from "../support.mjs";

/**
 * User-flow P3 end to end on the fakes (Task 19; spec §5.4 to §5.6, boards 4.1, 4.3, 4.4, 6.3): through the HUD, a
 * list batch of #51 and #52 and an epic batch of #60 (#61 to #63), and #70 added by its link, held for the user's Yes;
 * three Workers at once on a machine of three (issue #35: the machine's agents at once is the one limit); Pause while they implement (gh-51's call, its
 * Allow and `READY:`, the checks held, no new start), Resume (the checks once each); the list batch's PRs approved
 * reach MERGE?, merge, and the batch ends by itself with its report.
 *
 * Only the machine's 3 binds here: gh-61's place frees at its `READY:`, so the epic's limit of 2 never holds gh-63 for
 * long enough to read. The per-batch bind is `dispatch::tests::a_batch_limit_binds_below_the_machine` ("waits: <batch>
 * runs 1 agent at once").
 */

/** The list batch's Items, the epic batch's, and the loose one (`fixtures/github-batches/`). */
const LIST = ["acme-demo-51", "acme-demo-52"];
const EPIC = ["acme-demo-61", "acme-demo-62", "acme-demo-63"];
const LOOSE = "acme-demo-70";

/** A green CI rollup on a PR's head, as `prs.e2e.mjs` sets one. */
const GREEN = {
  state: "SUCCESS",
  contexts: { pageInfo: { hasNextPage: false }, nodes: [{ __typename: "CheckRun", name: "build", status: "COMPLETED", conclusion: "SUCCESS" }] },
};

/** How long a change on GitHub may wait for the next probe (`MIN_POLL`, a minute; the e2e app polls every 3 s), and its read. */
const PROBE_WAIT = 150_000;

/** The Check's runs (`scenarios.mjs`' batches Check): one working folder per line, a Worker's worktree. */
function checkRuns() {
  const log = join(process.env.JARVIS_E2E_SCENARIO_DIR, BATCHES_CHECK_LOG);
  return existsSync(log) ? readFileSync(log, "utf8").split("\n").filter(Boolean) : [];
}

/** The check runs in the worktree of the Worker `name` (`.claude/worktrees/<name>`). */
function checkRunsOf(name) {
  return checkRuns().filter((cwd) => cwd.endsWith(`/${name}`));
}

/** The Items whose Worker is `working` now: each holds an agent place (`dispatch::Places`). */
function working() {
  return Object.entries(store().hud.items)
    .filter(([, item]) => item.worker?.state === "working")
    .map(([id]) => id)
    .sort();
}

/** The open Questions of `kind` on Item `item`, as `[id, question]`. */
function openQuestions(kind, item) {
  const answered = new Set(Object.values(store().inbox).filter((doc) => doc.doneAt && doc.question).map((doc) => doc.question));
  return Object.entries(store().hud.questions ?? {}).filter(([id, question]) => question.kind === kind && question.item === item && !answered.has(id));
}

/** Presses the header's Pause or Resume (`data-action`), and waits until the workspace's pause reads `paused`. */
async function pauseOrResume(action, paused) {
  const button = await $(`[data-testid='pause'][data-action='${action}']`);
  await waitUntil(() => button.isEnabled(), { message: `${action} enabled` });
  await button.click();
  await waitUntil(() => Boolean(store().hud.workspace?.paused) === paused, { message: paused ? "the workspace paused" : "the workspace resumed" });
}

/**
 * New batch in the HUD (board 4.3): picks the `kind` source card, types `line`, waits for Jarvis's Understood and
 * presses Create batch (issue #35: no agents at once of the batch's own); resolves with the `newBatch` doc as the engine
 * took it.
 */
async function newBatchInHud(kind, line) {
  const before = new Set(Object.values(store().inbox).filter((doc) => doc.kind === "newBatch").map((doc) => doc.at));
  await $("[data-testid='new-batch']").click();
  await waitInPage(() => document.querySelector("[data-part='new-batch-dialog']")?.open === true, [], { message: "New batch open" });
  await $(`[data-part='source-cards'] [data-value='${kind}']`).click();
  await typeOver("[data-part='source-line']", line);
  await waitInPage(() => (document.querySelector("[data-part='source-read']")?.textContent ?? "").includes("Understood"), [], { message: `Jarvis understood ${line}` });
  const submit = await $("[data-part='new-batch-submit']");
  await waitUntil(() => submit.isEnabled(), { message: "Create batch enabled" });
  await submit.click();
  await waitInPage(() => document.querySelector("[data-part='new-batch-dialog']")?.open !== true, [], { message: "New batch closed" });
  return waitUntil(() => Object.values(store().inbox).find((doc) => doc.kind === "newBatch" && doc.doneAt && !before.has(doc.at)), { message: `the newBatch doc of ${line} taken` });
}

describe("batches in the app: a list, an epic and held loose work at once, the agents at once, Pause and Resume, a merge to the report", () => {
  let list;
  let epic;
  let listCard;
  let epicCard;
  let permission;

  it("New batch makes a list batch of #51 and #52: its start card lists both", async () => {
    const doc = await newBatchInHud("list", "acme/demo#51 #52");

    expect(doc).toMatchObject({ source: { type: "list", refs: ["acme/demo#51", "acme/demo#52"] }, note: null });
    expect(doc).not.toHaveProperty("agentsAtOnce");
    list = doc.batch;
    listCard = await waitForGate({ batch: list, items: LIST });
  });

  it("New batch makes an epic batch of #60: its start card lists its three sub-issues", async () => {
    const doc = await newBatchInHud("epic", "acme/demo#60");

    expect(doc).toMatchObject({ source: { type: "epic", ref: "acme/demo#60" }, note: null });
    epic = doc.batch;
    epicCard = await waitForGate({ batch: epic, items: EPIC });
    expect(batchOf(list).state).toBe("open");
  });

  it("Add work adds #70 by its link, Hold for my Yes: loose, rated, with a start card of its own", async () => {
    await $("[data-testid='add-work']").click();
    await waitInPage(() => document.querySelector("[data-part='add-dialog']")?.open === true, [], { message: "Add work open" });
    await typeOver("[data-part='add-links']", "acme/demo#70");
    const hold = await $("[data-part='after-rating']").$("button=Hold for my Yes");
    await hold.click();
    await waitUntil(async () => (await hold.getAttribute("aria-checked")) === "true", { message: "Hold for my Yes picked" });
    await $("[data-part='add-submit']").click();

    const doc = await waitUntil(() => Object.values(store().inbox).find((each) => each.kind === "addWork" && each.doneAt), { message: "the addWork doc taken" });
    expect(doc).toMatchObject({ refs: ["acme/demo#70"], hold: true, note: null });
    const [, card] = await waitUntil(() => looseStartCard(LOOSE), { timeout: 60_000, message: "#70's own start card" });
    expect(cardItems(card)).toEqual([LOOSE]);
    expect(store().hud.items[LOOSE].batch ?? null).toBeNull();
  });

  it("Start on both cards and the loose one: three Workers run at once, two in the list batch and one of the epic, on a machine of three; #62, #63 and #70 wait", async () => {
    expect(store().hosts[0].settings.agentsAtOnce).toBe(BATCHES_MACHINE_AGENTS);

    await pressStart(listCard, "start");
    await pressStart(epicCard, "start");
    await select(LOOSE);
    const [loose] = looseStartCard(LOOSE);
    await pressStart(loose, "start");

    await waitUntil(() => JSON.stringify(working()) === JSON.stringify(["acme-demo-51", "acme-demo-52", "acme-demo-61"]), {
      timeout: 60_000,
      message: "gh-51, gh-52 and gh-61 working",
    }).catch((error) => {
      throw new Error(`${error.message}; working: ${JSON.stringify(working())}`);
    });
    for (const name of ["gh-51", "gh-52", "gh-61"]) {
      expect(bgStarts(name)).toHaveLength(1);
    }
    // The machine is full: the epic's second place and the loose Item wait for one.
    for (const name of ["gh-62", "gh-63", "gh-70"]) {
      expect(bgStarts(name)).toHaveLength(0);
    }
  });

  it("Pause while they implement: gh-51's call asks a permission card, its place frees, and #62 does not start", async () => {
    await pauseOrResume("pause", true);

    [permission] = await waitUntil(() => openQuestions("permission", "acme-demo-51")[0], { timeout: 60_000, message: "gh-51's permission card" });
    // gh-51 waits on the user: its place is free, and the pause holds the start that would take it.
    await waitForItem("acme-demo-62", (item) => (item.next ?? "").startsWith("paused"), { timeout: 30_000, message: "#62's start held by the pause" });
    expect(bgStarts("gh-62")).toHaveLength(0);
    expect(bgStarts("gh-70")).toHaveLength(0);
  });

  it("the Allow passes while paused: gh-51 resumes, its READY: lands, and no check runs while the workspace is paused", async () => {
    await select("acme-demo-51");
    const taken = await approve(permission, "allow");

    expect(taken.note).toBe("allowed, gh-51 resumed");
    await waitUntil(() => resumes("gh-51").length === 1, { message: "gh-51's resume in the fake's log" });
    for (const item of ["acme-demo-51", "acme-demo-52", "acme-demo-61"]) {
      await waitForItem(item, () => history(item).includes("ready at 5f06c59"), { timeout: 60_000, message: `${item}'s READY: line` });
      await waitForItem(item, (found) => found.next === "paused: runs the checks after Resume", { message: `${item}'s checks held by the pause` });
    }
    expect(checkRuns()).toEqual([]);
    expect(bgStarts("gh-62")).toHaveLength(0);
  });

  it("Resume: the held checks run once for each READY Item, and the held start goes", async () => {
    await pauseOrResume("resume", false);

    await waitUntil(() => ["gh-51", "gh-52", "gh-61"].every((name) => checkRunsOf(name).length >= 1), { timeout: 60_000, message: "the checks of gh-51, gh-52 and gh-61" });
    await waitUntil(() => bgStarts("gh-62").length === 1, { timeout: 60_000, message: "gh-62 started" });
    for (const name of ["gh-51", "gh-52", "gh-61"]) {
      expect(checkRunsOf(name)).toHaveLength(1);
    }
  });

  it("the list batch's PRs, approved, reach MERGE?; Merge now merges each", async function () {
    this.timeout(2 * PROBE_WAIT + 120_000);
    for (const item of LIST) {
      const found = await waitForItem(item, (candidate) => candidate.class === "in-review" && candidate.pr?.number, { timeout: 60_000, message: `${item}'s PR` });
      // GitHub's PR head is the commit the engine pushed; the fake opens the PR on a made-up oid, which the clean up
      // after the merge could not read in the worktree. The worktree's HEAD is that commit (its checks ran on it).
      const [worktree] = checkRunsOf(`gh-${found.n}`);
      const head = execFileSync("git", ["-C", worktree, "rev-parse", "HEAD"], { encoding: "utf8" }).trim();
      await fakeScenario({ control: "pushHead", repo: "acme/demo", number: found.pr.number, oid: head });
      // GitHub's CI on the engine's PR (the fake opens it with no check run) and reviewer-a's approval of its head.
      await fakeScenario({ control: "setChecks", repo: "acme/demo", number: found.pr.number, rollup: GREEN });
      await fakeScenario({ control: "addReview", repo: "acme/demo", number: found.pr.number, login: "reviewer-a", state: "APPROVED" });
      // GitHub then moves the PR's merge state from BLOCKED to CLEAN; the fake opens a PR BLOCKED and leaves that move to
      // this control. Until it, G1 does not pass and no MERGE? is asked (spec §5.6: "When all lines pass").
      await fakeScenario({ control: "setMergeable", repo: "acme/demo", number: found.pr.number, value: "MERGEABLE" });
    }
    for (const item of LIST) {
      const [id, question] = await waitUntil(() => Object.entries(store().hud.questions).find(([qid]) => qid.startsWith(`merge-${item}-`)), {
        timeout: PROBE_WAIT,
        message: `${item}'s MERGE? card`,
      });
      expect(question.options).toEqual(["Merge now", "Wait"]);
      await select(item);
      await $(`[data-testid='question-${id}']`).waitForExist();
      await answer(id, "Merge now");
      await waitForItem(item, (candidate) => candidate.class === "done", { timeout: 60_000, message: `${item} merged` });
      expect(history(item).filter((line) => line === "merged")).toHaveLength(1);
    }
  });

  it("the list batch ends by itself: done, and its report shows 2 merged and Left behind: nothing", async function () {
    this.timeout(180_000);
    await waitUntil(() => batchOf(list)?.state === "done", { timeout: 120_000, message: `${list} done` }).catch((error) => {
      throw new Error(`${error.message}; ${list} is ${JSON.stringify(batchOf(list))}; ${LIST.map((item) => `${item}: ${JSON.stringify(history(item))}`).join("; ")}`);
    });
    expect(batchOf(epic).state).toBe("open");

    const report = `[data-part='batch-report'][data-batch='${list}']`;
    // The report opens once by itself; the chip (a ChipToggle: its menu's Close button and its notes carry `data-batch`
    // too) opens it when it did not. A press on an open chip would fold it, so it is pressed only while folded.
    const chip = `[data-part='batches'] button[aria-controls][data-batch='${list}']`;
    await waitUntil(() => $(report).isExisting(), { timeout: 10_000, message: "the report opens by itself" }).catch(async () => {
      if ((await $(chip).getAttribute("aria-expanded")) === "false") {
        await $(chip).click();
      }
    });
    await waitInPage((selector) => document.querySelector(`${selector} [data-tally='merged'] dd`)?.textContent === "2", [report], { message: "the report's 2 merged" });
    await waitInPage((selector) => (document.querySelector(`${selector} [data-part='left-behind']`)?.textContent ?? "").startsWith("Left behind: nothing"), [report], {
      timeout: 60_000,
      message: "the report's Left behind: nothing",
    });
  });
});
