import {
  answer,
  bgStarts,
  engineLogLines,
  fakeRecorded,
  fakeScenario,
  history,
  pressStart,
  readStore as store,
  select,
  shot,
  iterationOf,
  newBatch,
  waitForGate,
  waitForItem,
  waitUntil,
} from "../support.mjs";

// Plan 3A Task 15 on the fakes: Plan 3A's board and PRs (`fixtures/github-prs/`), the fake
// `claude`'s PR set (`fixtures/claude-prs/`) and a Setup whose board's done word is "Done"
// (`PRS_SETUP`). In review: acme-demo-21 on PR #31 (the app's branch `gh-21`, approved by
// reviewer-a, a Copilot thread the user answered), acme-demo-22 on PR #32 (a person's branch,
// not the app's: `otherPRs: follow`), acme-demo-27 on PR #37; acme-demo-26, whose one PR #36 is a draft,
// is `resume` (the board read's Class for a draft-only PR, so it is not followed); acme-demo-23 is the umbrella of #24 and #25, both closed by merged PRs before this Run.

/** PR #31's head in the fixture, and the head the spec pushes after the fix round. */
const HEAD_31 = "31".repeat(20);
const NEW_HEAD_31 = "51".repeat(20);

/** The fake's ids (`testkit::github`): PR #31's second thread (the one the spec opens), the PRs, the board's Done option and #21's card. */
const THREAD_31 = "PRRT_acme_demo_31_2";
const PR_31 = "PR_acme_demo_31";
const DONE_OPTION = "98236657";
const CARD_21 = "PVTI_acme7_demo_21";

/** The review round's text (`domain::follow::fix_text`, P1 Task 11), as the new Worker's `message:` gets it: the thread the spec opens, under its key. */
const REVIEW_FIX = `message: fix: PR #31 at ${HEAD_31.slice(0, 12)}. Open threads:\n`;

/** The thread the spec opens, under its key, as data in the round's fence (P1 Task 11 fix round 1). */
const THREAD_LINE = "\n[T1] src/app.rs:20 reviewer-a: Thread 2: handle the empty list.\n</data id=\"";

/** gh-21's reply to T1 (`fixtures/claude-prs/workers/gh-21.json`), which the engine posts on the thread. */
const REPLY_21 = "Handled the empty list; a test covers it.";

/** The last line of every reply the engine posts (`domain::fix_round::REPLY_MARKER`): it tells the engine's reply from the user's own comment. */
const REPLY_MARKER = "<!-- jarvis: reply -->";

/** The missing-approvals `choice` (`domain::pr_merge::missing_approvals_choice`) and its wait option. */
const MISSING = "Merge #32 without the approval of reviewer-b?";
const WAIT = "Wait for their approval";

/** MERGE? on #31 (`domain::pr_merge::confirm_choice`, spec §5.6): asked on every ready head. */
const MERGE_31 = "Merge #31?";

/** The umbrella's close `confirm` (`domain::umbrella::close_confirm`): every child closed, none merged by this Run. */
const CLOSE_23 = "Close umbrella #23?";

/** A green check rollup on a PR's head commit, as the fake serves PR #31's. */
const GREEN = {
  state: "SUCCESS",
  contexts: { pageInfo: { hasNextPage: false }, nodes: [{ __typename: "CheckRun", name: "build", status: "COMPLETED", conclusion: "SUCCESS" }] },
};

/** A Worker's turn ends within a poll of the agents list (`AGENTS_POLL`, 15 s). */
const WORKER_WAIT = 60_000;

/**
 * A fake change past the Yes is seen at the next probe (`MIN_POLL`, a minute), and its reaction lands a read or two later;
 * two probes, should one fall between the push and the approval (the approval then drops the re-request, as on GitHub).
 */
const PROBE_WAIT = 200_000;

/** The mutations the fake GitHub applied named `name`. */
async function applied(name) {
  return (await fakeRecorded()).mutations.filter((mutation) => mutation.operationName === name);
}

/** The MERGE? card of Question `id` as the page shows it: its check rows' labels and values, and its buttons' words. */
function mergeCard(id) {
  return browser.execute((sel) => {
    const card = document.querySelector(sel);
    return {
      rows: [...card.querySelectorAll("li")].map((row) => [...row.children].slice(1).map((part) => part.textContent.trim())),
      buttons: [...card.querySelectorAll("[data-action='answer']")].map((button) => [button.dataset.option, button.textContent]),
    };
  }, `[data-testid='question-${id}']`);
}

/** The selected Item's history rows as the eye reads them: the mark's sign, then the words (board 6.2). */
async function historyRows() {
  const toggle = await $("[data-part=tldr] [data-action=toggle-history]");
  if ((await toggle.getAttribute("aria-expanded")) !== "true") {
    await toggle.click();
  }
  return browser.execute(() =>
    [...document.querySelectorAll("[data-part=tldr] ol[aria-label=History] li")].map((row) =>
      `${row.querySelector("[data-mark] [aria-hidden=true]")?.textContent ?? ""} ${row.querySelector("[data-part=words]")?.textContent ?? ""}`.trim(),
    ),
  );
}

/** The answered Question ids of the inbox. */
function answered() {
  return new Set(Object.values(store().inbox).filter((doc) => doc.doneAt && doc.question).map((doc) => doc.question));
}

/** Waits for the one open Question of Item `item` that asks `text`; resolves with `[id, question]`. */
function waitForQuestion(item, text, { timeout = 30_000 } = {}) {
  const open = () => {
    const taken = answered();
    return Object.entries(store().hud.questions ?? {}).filter(([id, question]) => question.item === item && question.question === text && !taken.has(id));
  };
  return waitUntil(() => open().length === 1 && open()[0], { timeout, message: `${JSON.stringify(text)} on ${item}` }).catch((error) => {
    throw new Error(`${error.message}; the Questions are ${JSON.stringify(store().hud.questions)}`);
  });
}

/** The words of the selected Item's gate ring under the reactor (`GateRing`), G1 first. */
function ringWords() {
  return browser.execute(() => [...document.querySelectorAll("[data-part='gates'] svg path[data-gate]")].map((arc) => arc.getAttribute("data-word")));
}

describe("following PRs to their merge on the fakes (Plan 3A)", () => {
  it("before the Start, PR #31's ring shows its gates, the start card names the PRs it follows, and #26 on the draft #36 is not followed", async function () {
    // In the app PR #31's first read landed 30 to 90 s after the gate (the in-process tests, probing every quarter second, see no gap).
    this.timeout(200_000);
    await newBatch(iterationOf("acme/7"), { agentsAtOnce: 2 });
    const gate = await waitForGate();

    // The start card's rows say which PR each Item's Start lets the app follow (`StartRow.follows`).
    const followed = () => Object.fromEntries(store().hud.questions[gate].rows.filter((row) => row.follows !== null).map((row) => [row.item, row.follows]));
    expect(followed()).toMatchObject({ "acme-demo-21": 31, "acme-demo-22": 32 });
    const read = await waitForItem("acme-demo-21", (item) => item.pr?.wait !== undefined, { timeout: 90_000, message: "PR #31 read" }).catch(async (error) => {
      throw new Error(`${error.message}; the fake was asked ${JSON.stringify((await fakeRecorded()).operations)}; the log ends ${engineLogLines().slice(-15).join("\n")}`);
    });
    expect(read.pr.number).toBe(31);
    expect(read.pr.gates.slice(0, 2)).toEqual(["ok", "ok"]);
    await select("acme-demo-21");
    await waitUntil(async () => JSON.stringify((await ringWords()).slice(0, 3)) === JSON.stringify(store().hud.items["acme-demo-21"].pr.gates.slice(0, 3)), {
      message: "the ring showing PR #31's G1 to G3",
    }).catch(async (error) => {
      throw new Error(`${error.message}; the ring shows ${JSON.stringify(await ringWords())}, the store ${JSON.stringify(store().hud.items["acme-demo-21"].pr)}`);
    });
    const draft = store().hud.items["acme-demo-26"];
    expect([draft.class, draft.pr?.number, draft.pr?.wait]).toEqual(["resume", 36, undefined]);
    expect(Object.values(followed())).not.toContain(36);
    expect((await fakeRecorded()).mutations).toEqual([]);
  });

  it("the Yes reads a thread on #31 and starts gh-21 on its branch with the review round; its FIXED: is pushed, its reply posted on the thread, and the round ends", async function () {
    this.timeout(2 * WORKER_WAIT + 30_000);
    // Read by the Yes's own read of each followed PR, so no probe is waited for.
    await fakeScenario({ control: "addThread", repo: "acme/demo", number: 31, login: "reviewer-a" });
    await fakeScenario({ control: "setChecks", repo: "acme/demo", number: 32, rollup: GREEN });
    await fakeScenario({ control: "addReview", repo: "acme/demo", number: 32, login: "reviewer-a", state: "APPROVED" });
    await fakeScenario({ control: "addReview", repo: "acme/demo", number: 32, login: "reviewer-b", state: "COMMENTED" });
    const gate = await waitForGate();

    await pressStart(gate, "start");

    await waitUntil(() => bgStarts("gh-21").length === 1, { timeout: WORKER_WAIT, message: "gh-21 started" });
    const stdin = bgStarts("gh-21")[0].stdin;
    expect(stdin).toContain(REVIEW_FIX);
    expect(stdin).toContain(THREAD_LINE);
    expect(stdin).toContain("Resume the branch `gh-21`");
    await waitForItem("acme-demo-21", (item) => Object.values(item.history ?? {}).includes("fix round ended: PR #31"), {
      timeout: WORKER_WAIT,
      message: "gh-21's fix round ended",
    });
    expect(history("acme-demo-21").filter((line) => line.startsWith("fix sent: review"))).toHaveLength(1);
    expect(store().hud.items["acme-demo-21"].class).toBe("in-review");
    expect(await applied("MergePullRequest")).toEqual([]);
    // P1 Task 11: the engine pushed the round's commit onto the PR's branch, then posted the reply once.
    const lines = history("acme-demo-21");
    expect(lines.filter((line) => line.startsWith("pushed gh-21 at "))).toHaveLength(1);
    expect(lines).toContain("replied on src/app.rs:20");
    expect(lines.indexOf("replied on src/app.rs:20")).toBeGreaterThan(lines.findIndex((line) => line.startsWith("pushed gh-21 at ")));
    const replies = await applied("AddPullRequestReviewThreadReply");
    expect(replies.map((reply) => [reply.variables.threadId, reply.variables.body])).toEqual([[THREAD_31, `${REPLY_21}\n\n${REPLY_MARKER}`]]);
    // The round is listed on the PR (board 6.4): a review round by reviewer-a at the pushed head.
    const rounds = store().hud.items["acme-demo-21"].pr.rounds;
    expect(rounds.map((round) => [round.n, round.cause, round.by])).toEqual([[1, "review", "reviewer-a"]]);
    expect(rounds[0].head).toMatch(/^5f06c59/);
  });

  it("#32, not the app's, waits only for reviewer-b: its card asks to merge without them, and Wait merges nothing", async () => {
    const [id, question] = await waitForQuestion("acme-demo-22", MISSING);
    expect(question.options).toEqual([WAIT, "Merge now without them"]);
    await select("acme-demo-22");

    expect((await answer(id, WAIT)).note).toBeNull();

    expect((await applied("MergePullRequest")).filter((merge) => merge.variables.pullRequestId === "PR_acme_demo_32")).toEqual([]);
    expect(store().hud.items["acme-demo-22"].class).toBe("in-review");
  });

  it("umbrella #23, its children closed by others, asks to close; Yes comments a line per child and closes it once", async () => {
    const [id, confirm] = await waitForQuestion("acme-demo-23", CLOSE_23);
    expect(confirm.draft).toContain("acme/demo#24: https://github.com/acme/demo/pull/34, merged 2026-11-01");
    // #24 and #25 are Items of the view: #23 leads their territory (issue #45) and has no hex; its tab opens its panel.
    await select("acme-demo-23", { territory: true });

    await answer(id, "Yes");

    const closed = await waitForItem("acme-demo-23", (item) => Object.values(item.history ?? {}).includes("closed umbrella #23"), {
      message: "umbrella #23 closed",
    });
    expect(closed.class).toBe("done");
    const comments = (await applied("AddComment")).filter((mutation) => mutation.variables.subjectId === "I_acme_demo_23");
    expect(comments).toHaveLength(1);
    expect(comments[0].variables.body).toBe(confirm.draft);
    expect((await applied("CloseIssue")).map((mutation) => mutation.variables.issueId)).toEqual(["I_acme_demo_23"]);
  });

  it("the user's reply, a push and reviewer-a's approval of the new head: the thread is resolved, #31 asks MERGE?, merges at that head only after Merge now, its card moves to Done", async function () {
    this.timeout(PROBE_WAIT + 90_000);
    // One burst, so the next probe reads all three at once.
    await fakeScenario({ control: "replyThread", repo: "acme/demo", number: 31, id: THREAD_31, login: "acme-demo" });
    await fakeScenario({ control: "pushHead", repo: "acme/demo", number: 31, oid: NEW_HEAD_31 });
    await fakeScenario({ control: "addReview", repo: "acme/demo", number: 31, login: "reviewer-a", state: "APPROVED" });

    const [id, question] = await waitForQuestion("acme-demo-21", MERGE_31, { timeout: PROBE_WAIT });
    expect(id).toBe(`merge-acme-demo-21-${NEW_HEAD_31.slice(0, 12)}`);
    expect(question.options).toEqual(["Merge now", "Wait"]);
    // The fakes' Setup has no Check and no dev server (P1 Task 9, spec §5.3).
    expect(question.evidence).toBe(`All checks pass on ${NEW_HEAD_31.slice(0, 12)}. Method: squash. Nothing tested this change.`);
    // Protocol 6 (user-flow Task 12): the card's facts as the fake serves PR #31 (two green checks, 3 files).
    expect(question.merge.checks).toBe(2);
    expect(question.merge.files).toBe(3);
    expect(await applied("MergePullRequest")).toEqual([]);
    await select("acme-demo-21");
    // Board 6.1: #31's card is the MERGE? card, its rows exactly Conflicts, Checks and Review (no QA plan, so no
    // Manual QA row, Ruling 2-R3), its first button Merge.
    const card = `[data-testid='question-${id}']`;
    await $(card).waitForExist();
    const shown = await mergeCard(id);
    expect(shown.rows.map(([label]) => label)).toEqual(["Conflicts", "Checks", "Review"]);
    expect(shown.buttons).toEqual([
      ["0", "Merge"],
      ["1", "Wait"],
    ]);
    await browser.execute((sel) => document.querySelector(sel).scrollIntoView({ block: "start" }), card);
    await shot("prs", "prs-merge-card");

    // `answer` presses the option's place, 0: the card's Merge.
    await answer(id, "Merge now");

    const done = await waitForItem("acme-demo-21", (item) => item.class === "done", { timeout: 60_000, message: "acme-demo-21 done" });

    const lines = Object.values(done.history);
    expect(lines.filter((line) => line === "merged")).toHaveLength(1);
    expect((await applied("ResolveReviewThread")).map((mutation) => mutation.variables.threadId)).toContain(THREAD_31);
    const merges = await applied("MergePullRequest");
    expect(merges).toHaveLength(1);
    expect(merges[0].variables).toMatchObject({ pullRequestId: PR_31, expectedHeadOid: NEW_HEAD_31, mergeMethod: "SQUASH" });
    expect(merges[0].variables.expectedHeadOid).not.toBe(HEAD_31);
    await waitForItem("acme-demo-21", (item) => Object.values(item.history ?? {}).includes("moved to Done"), { message: "#21's card moved to Done" });
    const moves = (await applied("MoveStatus")).filter((mutation) => mutation.variables.itemId === CARD_21 && mutation.variables.optionId === DONE_OPTION);
    expect(moves).toHaveLength(1);
    // Spec §5.6: gh-21's clean up after the merge. The fakes' clone is no git repository, so its worktree's reads fail: one line, nothing removed, and #21 stays done.
    const cleaned = await waitForItem("acme-demo-21", (item) => Object.values(item.history ?? {}).some((line) => line.startsWith("could not clean up gh-21: ")), {
      message: "gh-21's clean-up line",
    });
    expect(Object.values(cleaned.history).filter((line) => /^(cleaned up|kept the worktree of|could not clean up|would clean up) /.test(line))).toHaveLength(1);
    expect(cleaned.class).toBe("done");
    // Board 6.2: the merged Item's history reads the merge in the board's words, with its mark, and the clean-up line.
    await waitUntil(async () => (await historyRows()).some((row) => row.includes("could not clean up gh-21: ")), { message: "#21's history shows the clean-up line" }).catch(async (error) => {
      throw new Error(`${error.message}; the history shows ${JSON.stringify(await historyRows())}`);
    });
    const rows = await historyRows();
    expect(rows.filter((row) => row === "✓ merged PR #31")).toHaveLength(1);
    await browser.execute(() => document.querySelector("[data-part=tldr] ol[aria-label=History]")?.scrollIntoView({ block: "center" }));
    await shot("prs", "prs-clean-up-line");
  });

  it("nothing else merges: #32 waits for reviewer-b, #26 on the draft #36 is not followed, and #23 is closed once", async () => {
    const merges = await applied("MergePullRequest");
    expect(merges.map((merge) => merge.variables.pullRequestId)).toEqual([PR_31]);
    const { items } = store().hud;
    expect(items["acme-demo-22"].class).toBe("in-review");
    expect([items["acme-demo-26"].class, items["acme-demo-26"].pr?.wait]).toEqual(["resume", undefined]);
    expect((await applied("CloseIssue")).map((mutation) => mutation.variables.issueId)).toEqual(["I_acme_demo_23"]);
    expect(bgStarts("gh-21")).toHaveLength(1);
  });
});
