import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  addOwnCommandAfterImplement,
  answer,
  applyFlowsInHud,
  bgStarts,
  changeFlow,
  claudeLog,
  closeSettings,
  describeOnFlow,
  fakeRecorded,
  fakeScenario,
  passQa,
  history,
  newBatch,
  newestFlowsDoc,
  openFlow,
  openQuestionsLed,
  pressStart,
  previewFlow,
  readStore as store,
  select,
  startCards,
  typeOver,
  waitAtRest,
  waitForItem,
  waitInPage,
  waitUntil,
} from "../support.mjs";

/**
 * User-flow P4 end to end on the fakes (Task 19, spec §9.5's Done when), through the HUD where the HUD is the user's way:
 *
 * - In Settings › Repositories › acme/demo › Flows, Feature's Review (step 9) is switched off and an own command
 *   `test -e NOPE` is added after Implement (7a); Apply sends one `flows` doc. Preview on #51 says "Skipped · switched
 *   off" on step 9 and shows 7a.
 * - #51 on Feature: no reviewer call reaches the fake `claude` (Done when 1: a step switched off does not run, and the
 *   preview said so); the own command fails its three fix rounds and the escalation's, the Item is BLOCKED, nothing is
 *   pushed and no PR is opened (Done when 2: an own command step that fails stops the PR). The command fixed to
 *   `test -e README.md` in the HUD does not move the blocked Item (D3: it keeps its copy); RETRY reads the flow again and
 *   the Item reaches MERGE? after its QA (acme/demo has a dev server: Feature's QA asks).
 * - A request on Quick task from Describe reaches MERGE? with no issue, no claim and no plan (its own new PR, R21); its
 *   Review runs (the positive control of #51's).
 * - #70 on its proposed Quick fix, with steps 12, 13 and 14 switched off (Ruling R3): no QA (Task 6 m6, against #51's),
 *   no MERGE? card and no merge ("Merge is switched off: …"), no fix round on a red check, and after a merge on GitHub
 *   (the fake's `mergePr`) done with no card move, issue close or cherry-pick.
 * - #52 on Research ends on a REPORT card; Make issues with one next step ticked makes one issue on the fake (R23).
 * - A second clone of acme/demo pushes `.jarvis/flows.json` with a new command in Quick fix; the next batch's read offers
 *   it on the flow file card, which names the command before the Yes, and Quick fix does not change until Use it
 *   (Done when 3).
 */

const REPO = "acme/demo";
const FEATURE_ITEM = "acme-demo-51";
const RESEARCH_ITEM = "acme-demo-52";
/** The Item that runs on the engine's proposed Quick fix, with steps 12 to 14 off. */
const QUICK_FIX_ITEM = "acme-demo-70";
const REQUEST_TEXT = "Add GET /version, which answers the app's version.";

/** The own command as first set (it fails in every worktree), and as fixed (the scenario's README.md is there). */
const FAILING = "test -e NOPE";
const PASSING = "test -e README.md";
const OWN_NAME = "Readme";

/** The command the second clone's flow file brings in Quick fix. */
const FILE_COMMAND = "make lint";

/** A green CI rollup on a PR's head, as `batches.e2e.mjs` sets one. */
const GREEN = {
  state: "SUCCESS",
  contexts: { pageInfo: { hasNextPage: false }, nodes: [{ __typename: "CheckRun", name: "build", status: "COMPLETED", conclusion: "SUCCESS" }] },
};

/** How long a change on GitHub may wait for the next probe (`MIN_POLL`, a minute; the e2e app polls every 3 s), and its read. */
const PROBE_WAIT = 150_000;

/** acme/demo's clone (`buildSite`). */
function clone() {
  return join(JSON.parse(process.env.JARVIS_E2E_CLONE_ROOTS)[REPO], "demo");
}

/** The Review step's Claude reviewer calls for issue `n` (`fake-claude`'s `change_review`). */
function reviewerCalls(n) {
  return claudeLog().filter(({ stdin }) => (stdin ?? "").includes(`Review the change for GitHub issue #${n} `));
}

/**
 * The ref of Worker `name`'s branch on the bare repository, "" when it was never pushed. A failed read throws (ls-remote
 * exits 0 with no output for a missing ref), and the read must see `main`, so a broken read never passes as "no push".
 */
function pushedBranch(name) {
  const refs = execFileSync("git", ["-C", clone(), "ls-remote", "origin", "refs/heads/main", `refs/heads/worktree-${name}`], { encoding: "utf8" });
  if (!/\srefs\/heads\/main$/m.test(refs)) {
    throw new Error(`the bare repository's refs read no main: ${JSON.stringify(refs)}`);
  }
  return refs
    .split("\n")
    .filter((line) => line.endsWith(`refs/heads/worktree-${name}`))
    .join("\n");
}

/** The fake GitHub's mutations, by operation name, in order. */
async function mutationNames() {
  return (await fakeRecorded()).mutations.map((mutation) => mutation.operationName);
}

/** How many times the engine probed the open PRs (`ProbePulls`, at most once a minute). */
async function prReads() {
  return (await fakeRecorded()).operations.filter((operation) => operation === "ProbePulls").length;
}

/** Waits until the engine probed the PRs `count` more times than `since`: the probe after the next shows the first one's reaction landed. */
async function readsPast(since, count = 2) {
  await waitUntil(async () => (await prReads()) >= since + count, { timeout: PROBE_WAIT * 2, interval: 1_000, message: `${count} more ProbePulls calls` });
}

/** The `--resume` calls of Worker `name` whose stdin starts with `lead`, in order. */
function resumesLed(name, lead) {
  return claudeLog().filter(({ argv, stdin }) => argv.includes("--resume") && argv.some((arg, at) => arg === "--name" && argv[at + 1] === name) && (stdin ?? "").startsWith(lead));
}

/** The open Questions of `kind` on Item `item`. */
function openOf(kind, item) {
  return openQuestionsLed("").filter(([, question]) => question.kind === kind && question.item === item);
}

/** GitHub's side of a PR the engine opened, for the follow to ask MERGE? (`batches.e2e.mjs`): head, CI, approval, mergeable. */
async function approvePr(item, worker) {
  const found = await waitForItem(item, (candidate) => candidate.class === "in-review" && candidate.pr?.number, { timeout: 90_000, message: `${item}'s PR` });
  const worktree = join(clone(), ".claude", "worktrees", worker);
  const head = execFileSync("git", ["-C", worktree, "rev-parse", "HEAD"], { encoding: "utf8" }).trim();
  await fakeScenario({ control: "pushHead", repo: REPO, number: found.pr.number, oid: head });
  await fakeScenario({ control: "setChecks", repo: REPO, number: found.pr.number, rollup: GREEN });
  await fakeScenario({ control: "addReview", repo: REPO, number: found.pr.number, login: "reviewer-a", state: "APPROVED" });
  await fakeScenario({ control: "setMergeable", repo: REPO, number: found.pr.number, value: "MERGEABLE" });
  return found;
}

/** Waits for `item`'s MERGE? card (`merge-<item>-<k>`). */
function mergeCard(item) {
  return waitUntil(() => openQuestionsLed(`merge-${item}-`)[0], { timeout: PROBE_WAIT, message: `${item}'s MERGE? card` });
}

describe("flows in the app: a step off, an own step that stops the PR, RETRY, Quick task, Research and a flow file", () => {
  let card;

  it("an Apply the engine refuses: a cherry-pick pattern that does not compile, its reason on the Apply bar, nothing taken", async () => {
    await openFlow(REPO, "feature");
    await $("[data-step-card='afterMerge'] [data-action='open-step']").click();
    await typeOver("input[placeholder='Release']", "Sprint");
    await typeOver("input[placeholder^='^v(']", "release-(");
    await typeOver("input[placeholder='release/$1']", "release/$1");
    const before = newestFlowsDoc(REPO)?.[0] ?? null;
    await $("[data-part='apply-bar'] [data-action='apply-settings']").click();
    await waitInPage(() => /^(The engine refused 1 of 1|Not applied)$/.test(document.querySelector("[data-part='apply-bar'] [data-part='heading']")?.textContent ?? ""), [], {
      message: "the Apply bar says the engine refused it",
    });
    const reasons = await browser.execute(() => [...document.querySelectorAll("[data-part='apply-bar'] [data-part='reason']")].map((line) => line.textContent));
    expect(reasons.join("\n")).toMatch(/cherryPick pattern is not a valid pattern/);
    // Refused at `inbox.add`: no flows doc was stored.
    expect(newestFlowsDoc(REPO)?.[0] ?? null).toBe(before);
    await $("[data-part='apply-bar'] [data-action='discard-settings']").click();
    await waitInPage(() => document.querySelector("[data-part='apply-bar']") === null, [], { message: "the Apply bar gone after Discard" });
    await closeSettings();
  });

  it("Feature in the Flows tab: Review switched off and an own command after Implement (7a); Apply sends one flows doc", async () => {
    await openFlow(REPO, "feature");
    const review = await $("[role='switch'][aria-label='Step 9 Review']");
    await waitUntil(async () => (await review.getAttribute("aria-checked")) === "true", { message: "Review on" });
    await review.click();
    await waitUntil(async () => (await review.getAttribute("aria-checked")) === "false", { message: "Review switched off" });

    await addOwnCommandAfterImplement(OWN_NAME, FAILING);
    await waitInPage(() => [...document.querySelectorAll("[data-step-card] [data-part='step-number']")].some((number) => number.textContent === "7a"), [], { message: "the own step's card 7a" });

    const doc = await applyFlowsInHud(REPO);
    const feature = doc.layer.flows.feature;
    expect(feature.steps.review.on).toBe(false);
    expect(feature.own).toHaveLength(1);
    expect(feature.own[0]).toMatchObject({ point: "afterImplement", name: OWN_NAME, kind: { kind: "command", command: FAILING } });
    // The HUD mints an own step's id: `o` and 12 random characters (R33).
    expect(feature.own[0].id).toMatch(/^o[0-9a-z]{12}$/);
    // Quick fix and Quick task keep their Review: only Feature changed.
    expect(doc.layer.flows["quick-fix"]).toBeUndefined();
  });

  it("Preview on #51 says Skipped · switched off on step 9 and shows the own step 7a (Done when 1, the preview)", async () => {
    await $("[data-action='tool-preview']").click();
    await typeOver("input[placeholder='#102, owner/repo#102 or its link']", "#51");
    await $("[data-action='preview-flow']").click();
    await waitInPage(() => document.querySelector("[data-part='flow-preview'] li[data-step='review']") !== null, [], { message: "the preview's rows" });

    const rows = await browser.execute(() =>
      [...document.querySelectorAll("[data-part='flow-preview'] li[data-step]")].map((row) => ({
        step: row.dataset.step,
        verdict: row.dataset.verdict,
        own: row.dataset.own === "true",
        number: row.querySelector("[data-part='number']")?.textContent,
        chip: row.querySelector("[data-part='verdict']")?.textContent,
        why: row.querySelector("[data-part='why']")?.textContent ?? "",
      })),
    );
    const review = rows.find((row) => row.step === "review");
    expect(`${review.chip} · ${review.why}`).toBe("Skipped · switched off");
    const own = rows.find((row) => row.own);
    expect(own).toMatchObject({ number: "7a", verdict: "runs" });
    // 7a comes right after 7, before the Checks (8).
    const numbers = rows.map((row) => row.number);
    expect(numbers.indexOf("7a")).toBe(numbers.indexOf("7") + 1);

    // The engine's own answer to the Preview (previewFlow's success path): the same verdicts.
    const reply = await previewFlow(REPO, "feature", `${REPO}#51`);
    expect(reply.ok).toBe(true);
    expect(reply.result.rows.find((row) => row.key === "review").verdict).toMatchObject({ kind: "skipped" });
    expect(reply.result.rows.some((row) => row.number === "7a")).toBe(true);
    await $("[data-part='flows-tab'] [data-action='close-tool']").click();
    await closeSettings();
  });

  it("a list batch of #51 and #52: #51 on Feature, #52 on Research, and Start", async () => {
    const doc = await newBatch({ type: "list", refs: [`${REPO}#51`, `${REPO}#52`] });
    // The fake's default rating is small, clear and safe: the engine proposes Quick fix (D4).
    await waitForItem(FEATURE_ITEM, (item) => item.flow === "quick-fix", { message: "#51 proposed Quick fix" });
    await changeFlow(FEATURE_ITEM, "feature");
    await changeFlow(RESEARCH_ITEM, "research");
    const [[id]] = startCards(doc.batch);
    await pressStart(id, "start");
    await waitUntil(() => bgStarts("gh-51").length === 1 && bgStarts("gh-52-cause").length === 1, { timeout: 60_000, message: "gh-51 and gh-52-cause started" });
  });

  it("#51: the own command fails its three fix rounds and the escalation's, the Item is BLOCKED, nothing pushed and no PR (Done when 1 and 2)", async function () {
    // Each turn ends within a poll of the agents list (15 s): three rounds, the escalation's start and its rounds.
    this.timeout(420_000);
    const blocked = await waitForItem(FEATURE_ITEM, (item) => item.class === "blocked", { timeout: 400_000, message: "#51 blocked" });
    const lines = history(FEATURE_ITEM);
    // Fix rounds 3 (§6.6): the first fail and three fix sends (rounds 1 to 4), then the escalation's fresh session and
    // its own four fails, then the block. Each fix's text names the failed command.
    const failed = (round) => `${OWN_NAME} failed: ${FAILING} (round ${round})`;
    const escalated = lines.indexOf(`escalated for ${OWN_NAME}: ${FAILING}`);
    expect(escalated).toBeGreaterThan(0);
    expect(lines.slice(0, escalated).filter((line) => line.startsWith(`${OWN_NAME} failed: `))).toEqual([1, 2, 3, 4].map(failed));
    expect(lines.slice(escalated).filter((line) => line.startsWith(`${OWN_NAME} failed: `))).toEqual([1, 2, 3, 4].map(failed));
    expect(lines.at(-1)).toBe(`${OWN_NAME} still fails: ${FAILING}`);
    const fixes = resumesLed("gh-51", `fix: the step ${OWN_NAME} ran \`${FAILING}\``);
    // Three to the first session, three to the escalation's.
    expect(fixes).toHaveLength(6);
    expect(bgStarts("gh-51")).toHaveLength(2);
    expect(blocked.next ?? "").toContain(OWN_NAME);
    // Done when 2: the failed own step stops the PR: no push, no PR.
    expect(blocked.pr ?? null).toBeNull();
    expect(pushedBranch("gh-51")).toBe("");
    const creates = (await fakeRecorded()).mutations.filter((mutation) => mutation.operationName === "CreatePullRequest");
    expect(creates).toEqual([]);
  });

  it("the command fixed to test -e README.md in the HUD leaves the blocked #51 as it is (D3); RETRY reads the flow again and reaches MERGE?", async function () {
    this.timeout(PROBE_WAIT + 180_000);
    await openFlow(REPO, "feature");
    const own = await waitUntil(
      () => browser.execute(() => [...document.querySelectorAll("[data-step-card]")].find((each) => each.querySelector("[data-part='step-number']")?.textContent === "7a")?.dataset.stepCard ?? null),
      { message: "the own step 7a's card" },
    );
    await $(`[data-step-card='${own}'] [data-action='open-step']`).click();
    await typeOver("input[placeholder='npm run lint']", PASSING);
    const doc = await applyFlowsInHud(REPO);
    expect(doc.layer.flows.feature.own[0]).toMatchObject({ id: own, kind: { kind: "command", command: PASSING } });
    await closeSettings();

    // A started Item keeps the flow its first start took (D3): the change alone runs nothing.
    const linesBefore = history(FEATURE_ITEM).length;
    await browser.pause(3_000);
    expect(store().hud.items[FEATURE_ITEM].class).toBe("blocked");
    expect(history(FEATURE_ITEM).length).toBe(linesBefore);

    await select(FEATURE_ITEM);
    const retry = await $(`[data-action='command'][data-type='retry'][data-item='${FEATURE_ITEM}']`);
    await waitUntil(() => retry.isEnabled(), { message: "#51's Retry enabled" });
    await retry.click();
    await waitUntil(() => history(FEATURE_ITEM).some((line) => line.includes("the flow was read again")), { timeout: 60_000, message: "#51's flow read again" });
    await waitUntil(() => history(FEATURE_ITEM).some((line) => line.startsWith(`${OWN_NAME} passed at `)), { timeout: 60_000, message: `${OWN_NAME} passed` });

    // Feature's QA is on and acme/demo has a dev server: the control of the Quick fix case below. The engine
    // serves the commit itself (bounded resources Task 11: no qa-serve message), and the QA card asks.
    await waitUntil(() => history(FEATURE_ITEM).some((line) => line.startsWith("QA server starts at ")), { timeout: 90_000, message: "#51's QA server" });
    expect(resumesLed("gh-51", "qa-serve")).toEqual([]);
    const [qa] = await waitUntil(() => openOf("qa", FEATURE_ITEM)[0], { timeout: 90_000, message: "#51's QA card" });
    await passQa(qa);

    await approvePr(FEATURE_ITEM, "gh-51");
    const [id, question] = await mergeCard(FEATURE_ITEM);
    expect(question.options).toEqual(["Merge now", "Wait"]);
    expect(id).toMatch(new RegExp(`^merge-${FEATURE_ITEM}-`));
    // Done when 1: #51 passed the Checks and reached MERGE? with step 9 off: no reviewer ran on any of its commits.
    expect(reviewerCalls(51)).toEqual([]);
    expect(history(FEATURE_ITEM)).toContain("skipped Review: switched off");
  });

  it("Describe on Quick task: the request's Item reaches MERGE? with no issue, no claim and no plan, on a new PR", async function () {
    this.timeout(PROBE_WAIT + 180_000);
    const request = await describeOnFlow(REQUEST_TEXT, REPO, "Quick task");
    expect(request).toMatchObject({ flow: "quick-task", repo: REPO });
    // Quick task's step 1 makes no issue: the words are a request Item at once, no draft card.
    expect(request.item).toBeTruthy();
    const item = request.item;
    expect(store().hud.items[item]).toMatchObject({ flow: "quick-task" });
    expect(history(item)).toContain("no issue: its flow makes none");

    await waitUntil(() => bgStarts("gh-demo-req-1").length === 1, { timeout: 90_000, message: "gh-demo-req-1 started" });
    const found = await approvePr(item, "gh-demo-req-1");
    await mergeCard(item);

    const { mutations } = await fakeRecorded();
    // No issue: nothing was created for it, and no claim (no issue assignee, no card moved for the request). The PR's
    // own assignee (issue #32: "assigned you to PR #n") is not a claim.
    expect(mutations.filter((mutation) => mutation.operationName === "CreateIssue")).toEqual([]);
    expect(history(item).some((line) => line.startsWith("assigned") && !line.startsWith("assigned you to PR"))).toBe(false);
    // No plan: no planner session and no plan reviewer call.
    expect(bgStarts("gh-demo-req-1-plan")).toEqual([]);
    expect(claudeLog().some(({ stdin }) => (stdin ?? "").includes("Review the work plan for GitHub issue"))).toBe(false);
    // Its own new PR (R21), opened from its own branch.
    const creates = mutations.filter((mutation) => mutation.operationName === "CreatePullRequest");
    expect(creates.some((create) => JSON.stringify(create.variables).includes("worktree-gh-demo-req-1"))).toBe(true);
    expect(found.pr.number).toBeTruthy();
    // The Review step's positive control: on Quick task it is on, so its Claude reviewer ran on the change.
    expect(claudeLog().some(({ stdin }) => /Review the change for GitHub issue #\S+ in acme\/demo\./.test(stdin ?? ""))).toBe(true);
    expect(history(item).some((line) => line.startsWith("review passed at "))).toBe(true);
  });

  it("Quick fix with Follow, Merge and After the merge switched off: #70, proposed Quick fix, gets no QA, no fix round, no merge and no step 14 (R3, m6)", async function () {
    this.timeout(PROBE_WAIT * 7);
    await openFlow(REPO, "quick-fix");
    for (const step of ["Step 12 Follow CI and reviews", "Step 13 Merge", "Step 14 After the merge"]) {
      const toggle = await $(`[role='switch'][aria-label='${step}']`);
      await waitUntil(async () => (await toggle.getAttribute("aria-checked")) === "true", { message: `${step} on` });
      await toggle.click();
      await waitUntil(async () => (await toggle.getAttribute("aria-checked")) === "false", { message: `${step} switched off` });
    }
    const doc = await applyFlowsInHud(REPO);
    const steps = doc.layer.flows["quick-fix"].steps;
    expect([steps.follow.on, steps.merge.on, steps.afterMerge.on]).toEqual([false, false, false]);
    await closeSettings();

    const batch = await newBatch({ type: "list", refs: [`${REPO}#70`] });
    // The engine's own proposal (D4), not a pick: Quick fix, whose QA is off.
    const rated = await waitForItem(QUICK_FIX_ITEM, (item) => item.flow === "quick-fix", { message: "#70 proposed Quick fix" });
    expect(rated.flowProposed ?? null).not.toBeNull();
    const [[start]] = startCards(batch.batch);
    await pressStart(start, "start");

    // Its PR opens with no QA: acme/demo has a dev server (the Feature control #51 above got its QA server and its
    // QA card), and Quick fix's step 10 is off.
    const opened = await waitForItem(QUICK_FIX_ITEM, (item) => item.class === "in-review" && item.pr?.number, { timeout: 120_000, message: "#70's PR" });
    expect(resumesLed("gh-70", "qa-serve")).toEqual([]);
    expect(history(QUICK_FIX_ITEM).some((line) => line.startsWith("QA server starts at "))).toBe(false);
    expect(claudeLog().some(({ stdin }) => (stdin ?? "").startsWith("Write the manual QA plan for GitHub issue #70 "))).toBe(false);
    expect(Object.values(store().hud.questions).filter((question) => question.kind === "qa" && question.item === QUICK_FIX_ITEM)).toEqual([]);
    const number = opened.pr.number;

    // Step 13 off: green, approved and mergeable, and still no MERGE? card and no merge; the Item waits on the user.
    const head = execFileSync("git", ["-C", join(clone(), ".claude", "worktrees", "gh-70"), "rev-parse", "HEAD"], { encoding: "utf8" }).trim();
    await fakeScenario({ control: "pushHead", repo: REPO, number, oid: head });
    await fakeScenario({ control: "setChecks", repo: REPO, number, rollup: GREEN });
    await fakeScenario({ control: "addReview", repo: REPO, number, login: "reviewer-a", state: "APPROVED" });
    await fakeScenario({ control: "setMergeable", repo: REPO, number, value: "MERGEABLE" });
    await waitForItem(QUICK_FIX_ITEM, (item) => item.next === "Merge is switched off: merge or close the PR on GitHub", { timeout: PROBE_WAIT * 2, message: "#70 waits: Merge is switched off" });
    await readsPast(await prReads());
    expect(openQuestionsLed(`merge-${QUICK_FIX_ITEM}-`)).toEqual([]);
    expect(await mutationNames()).not.toContain("MergePullRequest");

    // Step 12 off: a red check on the PR's head sends no fix round, re-requests no review and writes nothing.
    const before = (await mutationNames()).length;
    await fakeScenario({
      control: "setChecks",
      repo: REPO,
      number,
      rollup: { state: "FAILURE", contexts: { pageInfo: { hasNextPage: false }, nodes: [{ __typename: "CheckRun", name: "build", status: "COMPLETED", conclusion: "FAILURE" }] } },
    });
    await waitForItem(QUICK_FIX_ITEM, (item) => (item.next ?? "").endsWith("Follow CI and reviews is switched off"), { timeout: PROBE_WAIT * 2, message: "#70: a red check while Follow is off" });
    await readsPast(await prReads());
    expect(resumesLed("gh-70", "fix:")).toEqual([]);
    expect(bgStarts("gh-70")).toHaveLength(1);
    expect((await mutationNames()).slice(before)).toEqual([]);
    // The engine's own line for a round it sends is "fix sent: <what> @ <sha12> <time>" (`follow::FIX_SENT`).
    expect(history(QUICK_FIX_ITEM).some((line) => /^fix sent: |fix round|^review round /.test(line))).toBe(false);

    // Step 14 off: the PR merged on GitHub ends the Item done, with no card move, no issue close and no cherry-pick;
    // only the clean up's delete of the engine's own head branch may write.
    const merged = (await mutationNames()).length;
    await fakeScenario({ control: "mergePr", repo: REPO, number });
    await waitForItem(QUICK_FIX_ITEM, (item) => item.class === "done", { timeout: PROBE_WAIT * 2, message: "#70 done after the merge on GitHub" });
    const lines = history(QUICK_FIX_ITEM);
    expect(lines).toContain("merged");
    expect(lines).toContain("skipped After the merge: switched off");
    expect((await mutationNames()).slice(merged).filter((name) => name !== "DeleteRef")).toEqual([]);
    expect(lines.some((line) => /^moved to |^closed #|cherry-pick/.test(line))).toBe(false);
  });

  it("#52 on Research ends on a REPORT card; Make issues with one next step ticked makes one issue on the fake", async function () {
    this.timeout(120_000);
    const id = `${RESEARCH_ITEM}-report`;
    await waitUntil(() => openQuestionsLed(id)[0], { timeout: 90_000, message: "#52's REPORT card" });
    expect(store().hud.questions[id].kind).toBe("report");
    // Research makes no push, PR, Checks or review (D7).
    expect(store().hud.items[RESEARCH_ITEM].pr ?? null).toBeNull();

    await select(RESEARCH_ITEM);
    const card = `[data-testid='question-${id}']`;
    await waitAtRest(card);
    // Every next step not made yet starts ticked: step 1 (index 1) is unticked, so only step 0 is made.
    const second = await $(`${card} [data-part='report-next'] input[data-value='1']`);
    await waitUntil(() => second.isSelected(), { message: "the second next step ticked at first" });
    await second.click();
    await waitUntil(async () => !(await second.isSelected()), { message: "the second next step unticked" });
    expect(await $(`${card} [data-part='report-next'] input[data-value='0']`).isSelected()).toBe(true);
    const make = await $(`${card} [data-action='report-make-issues']`);
    // The rendered text, in the button's capitals.
    await expect(make).toHaveText(/^make 1 issue$/i);
    await waitUntil(() => make.isEnabled(), { message: "Make issues enabled" });
    await make.click();

    await waitUntil(async () => (await fakeRecorded()).mutations.filter((mutation) => mutation.operationName === "CreateIssue").length === 1, {
      timeout: 60_000,
      message: "one CreateIssue on the fake",
    });
    // The card is asked again with the issue made for step 0 (R23), and no second issue follows.
    await waitUntil(() => store().hud.questions[id]?.made?.[0], { timeout: 30_000, message: "the REPORT card's made issue" });
    expect(store().hud.questions[id].made[1]).toBeNull();
    await browser.pause(2_000);
    expect((await fakeRecorded()).mutations.filter((mutation) => mutation.operationName === "CreateIssue")).toHaveLength(1);
  });

  it("a second clone pushes .jarvis/flows.json with a new command: the next batch offers it on its card, the command named before the Yes (Done when 3)", async function () {
    this.timeout(180_000);
    // A teammate's clone of the same repository: the file reaches GitHub (here the bare repository) from there.
    mkdirSync(process.env.JARVIS_E2E_SCENARIO_DIR, { recursive: true });
    const other = join(process.env.JARVIS_E2E_SCENARIO_DIR, "teammate");
    const bare = execFileSync("git", ["-C", clone(), "config", "remote.origin.pushurl"], { encoding: "utf8" }).trim();
    execFileSync("git", ["clone", "-q", bare, other]);
    const file = {
      jarvis: 1,
      flows: {
        "quick-fix": {
          own: [
            {
              id: "o1",
              point: "afterImplement",
              kind: { kind: "command", command: FILE_COMMAND },
              name: "Lint",
              settings: { on: true, decides: "automatic", runWhen: { kind: "always" }, ifFails: "stop", options: { kind: "none" } },
            },
          ],
        },
      },
    };
    mkdirSync(join(other, ".jarvis"), { recursive: true });
    writeFileSync(join(other, ".jarvis", "flows.json"), `${JSON.stringify(file, null, 2)}\n`);
    const env = { ...process.env, GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null" };
    execFileSync("git", ["-C", other, "-c", "user.name=teammate", "-c", "user.email=teammate@example.com", "-c", "commit.gpgsign=false", "add", ".jarvis/flows.json"], { env });
    execFileSync("git", ["-C", other, "-c", "user.name=teammate", "-c", "user.email=teammate@example.com", "-c", "commit.gpgsign=false", "commit", "-q", "-m", "Share the flows"], { env });
    execFileSync("git", ["-C", other, "push", "-q", "origin", "HEAD:main"], { env });

    const before = await previewFlow(REPO, "quick-fix", `${REPO}#61`);
    expect(before.ok).toBe(true);
    expect(before.result.rows.some((row) => row.number === "7a")).toBe(false);

    // The next batch's read of the repository fetches the default branch and finds the file.
    await newBatch({ type: "list", refs: [`${REPO}#61`] });
    const id = "flowfile-acme--demo";
    [, card] = await waitUntil(() => openQuestionsLed(id)[0], { timeout: 60_000, message: "the flow file card" });
    expect(card.kind).toBe("flowFile");
    expect(card.first).toBe(true);
    expect(card.newCommands).toContain(FILE_COMMAND);

    // The card names the command before the Yes, in the HUD.
    const shown = `[data-testid='question-${id}']`;
    await waitAtRest(shown);
    await waitInPage(
      (selector, command) => (document.querySelector(`${selector} [data-part='new-commands']`)?.textContent ?? "").includes(command),
      [shown, FILE_COMMAND],
      { message: "the card's new command" },
    );
    expect(await $(`${shown} [data-action='accept-file']`).isExisting()).toBe(true);

    // Never applied by itself: Quick fix has no 7a while the card waits, and no layer took the file.
    await browser.pause(3_000);
    const waiting = await previewFlow(REPO, "quick-fix", `${REPO}#61`);
    expect(waiting.result.rows.some((row) => row.number === "7a")).toBe(false);
    expect(store().hud.flowFiles?.[REPO]?.accepted ?? null).toBeNull();
  });

  it("Use it takes the file: Quick fix shows the file's command as 7a", async () => {
    const id = "flowfile-acme--demo";
    await $(`[data-testid='question-${id}'] [data-action='accept-file']`).click();
    await waitUntil(async () => (await previewFlow(REPO, "quick-fix", `${REPO}#61`)).result.rows.some((row) => row.number === "7a"), {
      timeout: 30_000,
      message: "Quick fix's 7a from the file",
    });
    expect(store().hud.flowFiles?.[REPO]?.accepted ?? null).not.toBeNull();
  });
});
