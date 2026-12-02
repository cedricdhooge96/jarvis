// User-flow P2 Task 16: the plan card, the permission relay and the Review step end to end on the
// fakes. One Todo Item, acme/demo#41 (`fixtures/github-setup/`); acme/demo is connected on the
// scenario's Setup (`p2Setup`: Ask for every command, one Check) and flows (`p2Flows`, user-flow P4: a
// plan for every Item, the Claude reviewer and a Command reviewer, `fake-reviewer`). The fake `claude` plays
// `fixtures/claude-plan-review-permission/`:
// - gh-41-plan writes its plan in the plan-item skill's shape: the plan card, no Worker before Approve;
// - gh-41 is held on `npm run e2e:smoke` (its job state's `needs` only, fact F8): Allow;
// - its copy is held on `npm run e2e:smoke -- --x` (a pending call): Always, cut to a prefix;
// - its `READY:`: the checks pass, the Claude reviewer finds a Critical (once), a fix round;
// - its `FIXED:` (a new commit): the checks and the review pass, the engine pushes and opens the PR.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { P2_HELD } from "../scenarios.mjs";
import {
  answerGate,
  featureOnStartCard,
  answerPlan,
  approve,
  bgStarts,
  claudeLog,
  closeSettings,
  fakeRecorded,
  history,
  openRepository,
  openSettings,
  readStore as store,
  resumes,
  select,
  shownWords,
  iterationOf,
  newBatch,
  stripMarks,
  typeOver,
  waitAtRest,
  waitForItem,
  waitInPage,
  waitUntil,
} from "../support.mjs";

/** The board's one Todo Item, its repository, its Worker and its planner. */
const ITEM = "acme-demo-41";
const REPO = "acme/demo";
const WORKER = "gh-41";
const PLANNER = "gh-41-plan";

/** The second call gh-41's copy is held on: the first with one more argument. */
const HELD_AGAIN = `${P2_HELD} -- --x`;

/** The allow list's prefix entry Always adds, as `--settings` names it (`allow_list::rules_of`). */
const PREFIX_RULE = `Bash(${P2_HELD}:*)`;

/** The plan card's "You decide" point (`fixtures/claude-plan-review-permission/workers/gh-41-plan.json`) and the answer the spec picks. */
const POINT = "Which port does the smoke test use?";
const PICKED = "4400";

/** A start's last prompt line naming the staged plan (`worker::PLAN_LINE`), its path captured. */
const PLAN_LINE = /A work plan for this Item, approved by the user, is at (\S+): follow it/;

/** The Claude reviewer's Critical finding (`review/acme-demo-41.json`) and the Command reviewer's Minor one (`reviewer/fake-reviewer.json`). */
const CRITICAL = "The check passes when /health answers 500.";
const MINOR = "The smoke test names no timeout.";

/** Agent and Worker turns end within a poll of the agents list (`AGENTS_POLL`, 15 s). */
const TURN_WAIT = 90_000;

/** The answered Question ids of the inbox. */
function answered() {
  return new Set(Object.values(store().inbox).filter((doc) => doc.doneAt && doc.question).map((doc) => doc.question));
}

/** The open Questions of `kind` on {@link ITEM}, as `[id, question]`. */
function openQuestions(kind) {
  const taken = answered();
  return Object.entries(store().hud.questions ?? {}).filter(([id, question]) => question.kind === kind && question.item === ITEM && !taken.has(id));
}

/** Waits for the one open Question of `kind` on {@link ITEM}; resolves with `[id, question]`. */
function waitForQuestion(kind, { timeout = TURN_WAIT } = {}) {
  return waitUntil(() => openQuestions(kind).length === 1 && openQuestions(kind)[0], { timeout, message: `the ${kind} Question on ${ITEM}` }).catch((error) => {
    throw new Error(`${error.message}; ${ITEM}'s history: ${JSON.stringify(history(ITEM))}`);
  });
}

/** Waits until `check` holds, its timeout's error naming `what` and the Item's history lines. */
function waitWithHistory(check, what, timeout = TURN_WAIT) {
  return waitUntil(check, { timeout, message: what }).catch((error) => {
    throw new Error(`${error.message}; ${ITEM}'s history: ${JSON.stringify(history(ITEM))}`);
  });
}

/**
 * A strip of every step: `done` for those listed, each listed other mark as named, the rest `next`, but step 13: Merge
 * is Ask me by default, so a coming Merge is `asks` (Ruling R46).
 */
function strip(marks) {
  const steps = ["1", "2", "3", "4", "4b", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15"];
  return Object.fromEntries(steps.map((step) => [step, marks[step] ?? (step === "13" ? "asks" : "next")]));
}

/** `marks` for each step of `steps`. */
function each(steps, mark) {
  return Object.fromEntries(steps.map((step) => [step, mark]));
}

/** Waits until the panel's strip of {@link ITEM} is `wanted`. */
async function expectStrip(wanted, what) {
  await select(ITEM);
  await waitUntil(async () => JSON.stringify(await stripMarks()) === JSON.stringify(wanted), { message: `the step strip ${what}` }).catch(async (error) => {
    throw new Error(`${error.message}: it shows ${JSON.stringify(await stripMarks())}`);
  });
}

/** The `-p` calls of the Review step's Claude reviewer for #41. */
function claudeReviews() {
  return claudeLog().filter(({ argv, stdin }) => argv.includes("-p") && stdin?.includes("Review the change for GitHub issue #41 in acme/demo."));
}

/** The Command reviewer's calls (`fake-reviewer`'s log). */
function commandReviews() {
  try {
    return readFileSync(join(process.env.JARVIS_E2E_SCENARIO_DIR, "reviewer.log"), "utf8").split("\n").filter(Boolean).map((line) => JSON.parse(line));
  } catch {
    return [];
  }
}

/** The allow rules a logged `--bg` call's `--settings` passed. */
function allowOf(call) {
  return call.settings?.permissions?.allow ?? [];
}

/** The value after `flag` in `argv`. */
function flagOf(argv, flag) {
  const at = argv.indexOf(flag);
  return at < 0 ? null : argv[at + 1];
}

describe("User-flow P2 on the fakes: the plan card, two held calls, Always allow, the Review step's fix round, the PR", () => {
  let planCard;

  it("the gate's Yes starts the planner; its plan comes as a plan card of at most 120 words, and no Worker starts", async () => {
    await newBatch(iterationOf("acme/7"), { agentsAtOnce: 2 });
    // Since user-flow P4 (D4) the fake's rating proposes Quick fix, whose plan the reviewer approves with no card: Feature.
    await featureOnStartCard();
    expect((await answerGate("start")).note).toBeNull();

    const [id, question] = await waitForQuestion("plan");
    expect(id).toMatch(new RegExp(`^${ITEM}-plan-\\d+$`));
    expect(question.card.words).toBeGreaterThan(0);
    expect(question.card.words).toBeLessThanOrEqual(120);
    expect(question.card.outcome).toBe("GET /health answers 200, and a smoke test proves it.");
    expect(question.card.decide).toEqual([{ question: POINT, answers: ["4300", PICKED], default: 0 }]);
    expect(question.card.review).toEqual({ kind: "approve", minor: 0 });
    expect(bgStarts(PLANNER)).toHaveLength(1);
    // The reviewer's approve rides on the card: no Worker starts before the user's Approve.
    expect(bgStarts(WORKER)).toHaveLength(0);

    planCard = id;
    await select(ITEM);
    await expect($(`[data-testid='question-${id}'] [data-action='plan-approve']`)).toBeDisplayed();
    // The words the user reads in the six fields: at most 120, and never more than the engine counted.
    const shown = await shownWords(id);
    expect(shown).toBeGreaterThan(0);
    expect(shown).toBeLessThanOrEqual(120);
    expect(shown).toBeLessThanOrEqual(question.card.words);
    // The claim (step 4) waits for the Item's own Worker (`domain::claim`): it is still next behind the plan. No dev server: no QA.
    await expectStrip(strip({ ...each(["1", "2", "3"], "done"), "4b": "skipped", 5: "yours", 10: "skipped" }), "on the plan card");
  });

  it("Approve with the second answer picked: gh-41 starts in Ask mode, its prompt naming the staged plan with the user's decision", async () => {
    const doc = await answerPlan(planCard, "approve", { picks: { 0: PICKED } });

    expect([doc.verdict, doc.picks, doc.note ?? null]).toEqual(["approve", [1], null]);
    const [start] = await waitWithHistory(() => bgStarts(WORKER).length === 1 && bgStarts(WORKER), `${WORKER} started`);

    const staged = start.stdin.match(PLAN_LINE)?.[1];
    expect(staged).toBeDefined();
    expect(readFileSync(staged, "utf8")).toContain(`## Your decisions\n\n${POINT}: ${PICKED}\n`);
    // Ask for every command (D9): `acceptEdits`, the baseline's local git and the Check (D11).
    expect(flagOf(start.argv, "--permission-mode")).toBe("acceptEdits");
    expect(allowOf(start)).toEqual(expect.arrayContaining(["Bash(git status:*)", "Bash(git commit:*)", `Bash(${process.execPath} check.mjs)`]));
    expect(allowOf(start)).not.toContain(PREFIX_RULE);
  });

  it(`gh-41 is held on ${P2_HELD}, named only by its job state: a permission card; Allow relays --allowedTools Bash(${P2_HELD})`, async () => {
    const [id, question] = await waitForQuestion("permission");
    expect([question.tool, question.command, question.agent]).toEqual(["Bash", P2_HELD, WORKER]);
    expect(question.always).toBe(P2_HELD);
    await select(ITEM);
    await expectStrip(strip({ ...each(["1", "2", "3", "4", "5", "6"], "done"), "4b": "skipped", 7: "yours", 10: "skipped" }), "on the first permission card");

    const taken = await approve(id, "allow");

    expect(taken.note).toBe(`allowed, ${WORKER} resumed`);
    const [relay] = await waitWithHistory(() => resumes(WORKER).length === 1 && resumes(WORKER), "the Allow's relay");
    const at = relay.argv.indexOf("--allowedTools");
    expect(relay.argv.slice(at, at + 3)).toEqual(["--allowedTools", `Bash(${P2_HELD})`, "--"]);
    expect(flagOf(relay.argv, "--permission-mode")).toBe("acceptEdits");
    expect(bgStarts(WORKER)).toHaveLength(1);
  });

  it(`held again on ${HELD_AGAIN}: Always opens the field with the whole command; cut to ${P2_HELD}, Allow and add`, async () => {
    const [id, question] = await waitForQuestion("permission");
    expect(question.command).toBe(HELD_AGAIN);
    expect(question.always).toBe(HELD_AGAIN);
    const card = `[data-testid='question-${id}']`;
    await select(ITEM);
    await waitAtRest(card);

    await $(`${card} [data-action='always-open']`).click();
    const field = `${card} [data-action='always-text']`;
    await expect($(field)).toHaveValue(HELD_AGAIN);
    await typeOver(field, P2_HELD);
    const add = await $(`${card} [data-action='always-add']`);
    await waitUntil(() => add.isEnabled(), { message: "Allow and add enabled" });
    await add.click();

    const doc = await waitUntil(() => Object.values(store().inbox).find((each) => each.kind === "approval" && each.question === id && each.doneAt), {
      message: `the Allow and add of ${id} taken`,
    });
    expect([doc.decision, doc.always]).toEqual(["allow", P2_HELD]);
    expect(history(ITEM)).toContain(`always allowed in ${REPO}: ${P2_HELD}`);
    const relays = await waitWithHistory(() => resumes(WORKER).length === 2 && resumes(WORKER), "the Always's relay");
    const at = relays[1].argv.indexOf("--allowedTools");
    expect(relays[1].argv.slice(at, at + 3)).toEqual(["--allowedTools", `Bash(${HELD_AGAIN})`, "--"]);
  });

  it(`the Permissions tab lists ${P2_HELD} SET HERE`, async () => {
    await openSettings("repositories");
    await openRepository(REPO, "permissions");

    const entry = `[data-part='repositories'] [data-repo='${REPO}'] [data-repo-page='permissions'] [data-entry='${P2_HELD}']`;
    await waitInPage((selector) => document.querySelector(selector) !== null, [entry], { message: `the ${P2_HELD} entry` });
    await expect($(`${entry} [data-part='source']`)).toHaveAttribute("data-source", "set here");
    await expect($(entry)).toHaveText(expect.stringContaining(P2_HELD));
    await closeSettings();
  });

  it("READY: the checks pass; the Claude reviewer's Critical finding is a fix round, whose resume's --settings holds the new prefix", async () => {
    const relays = await waitWithHistory(() => resumes(WORKER).length === 3 && resumes(WORKER), "the review's fix round");
    const ready = history(ITEM).find((line) => line.startsWith("ready at "))?.slice("ready at ".length);
    expect(ready).toMatch(/^[0-9a-f]{7}$/);
    expect(history(ITEM)).toContain(`checks passed at ${ready}`);
    expect(history(ITEM).some((line) => line.startsWith("review found 2 (1 blocking) at "))).toBe(true);

    const fix = relays[2];
    expect(fix.stdin.startsWith("fix: review at ")).toBe(true);
    expect(fix.stdin).toContain(CRITICAL);
    expect(fix.stdin).not.toContain(MINOR);
    expect(allowOf(fix)).toContain(PREFIX_RULE);
    expect(flagOf(fix.argv, "--permission-mode")).toBe("acceptEdits");
    expect(claudeReviews()).toHaveLength(1);
    expect(commandReviews()).toHaveLength(1);
    // A reviewer's fix round is the Review step's own (step 9), current while gh-41 works on it (its turn takes 20 s).
    expect(history(ITEM).some((line) => line.startsWith(`${WORKER}: FIXED: `))).toBe(false);
    await expectStrip(strip({ ...each(["1", "2", "3", "4", "5", "6", "7", "8"], "done"), "4b": "skipped", 9: "current", 10: "skipped" }), "during the review's fix round");
    expect(history(ITEM).some((line) => line.startsWith(`${WORKER}: FIXED: `))).toBe(false);
  });

  it("FIXED: the checks and the review pass; the Minor finding goes back once for a reason; the engine pushes and opens the PR, the Minor finding and its reason under Review notes", async () => {
    const item = await waitForItem(ITEM, (candidate) => candidate.class === "in-review", { timeout: TURN_WAIT, message: `${ITEM} in review` });

    const fixed = history(ITEM).find((line) => line.startsWith(`${WORKER}: FIXED: `))?.slice(`${WORKER}: FIXED: `.length);
    expect(fixed).toMatch(/^[0-9a-f]{7}$/);
    expect(history(ITEM)).toContain(`checks passed at ${fixed}`);
    expect(history(ITEM).some((line) => line.startsWith(`review passed at ${fixed}`))).toBe(true);
    // Issue #88: the Minor finding went back to the Worker once, which kept it with a reason.
    expect(history(ITEM).some((line) => line.startsWith(`review notes sent at ${fixed}`))).toBe(true);
    const notes = resumes(WORKER)[3];
    expect(notes.stdin.startsWith(`fix: review notes at ${fixed}`)).toBe(true);
    expect(notes.stdin).toContain(MINOR);
    expect(history(ITEM).some((line) => line.startsWith(`pushed worktree-${WORKER} at ${fixed}`))).toBe(true);
    expect(claudeReviews()).toHaveLength(2);
    expect(commandReviews()).toHaveLength(2);

    const number = item.pr?.number;
    expect(history(ITEM)).toContain(`PR #${number} opened: https://github.com/${REPO}/pull/${number}`);
    const { mutations } = await fakeRecorded();
    const creates = mutations.filter((mutation) => mutation.operationName === "CreatePullRequest");
    expect(creates).toHaveLength(1);
    const { headRefName, body } = creates[0].variables;
    expect(headRefName).toBe(`worktree-${WORKER}`);
    expect(body).toContain("Closes #41");
    expect(body).toContain("## Review notes");
    expect(body).toContain(MINOR);
    expect(body).toContain("Why it stays: The CI job that runs the smoke test has its own timeout.");
    expect(bgStarts(WORKER)).toHaveLength(1);
  });

  it("with the PR open the step strip shows 1 to 9 and 11 done, 4b and 10 skipped, and 12 current: the PR waits on reviewer-a, not on you", async () => {
    // No Question of the Item waits on the user: the plan card and both permission cards are answered.
    expect(openQuestions("plan")).toEqual([]);
    expect(openQuestions("permission")).toEqual([]);

    await expectStrip(
      strip({ ...each(["1", "2", "3", "4", "5", "6", "7", "8", "9", "11"], "done"), "4b": "skipped", 10: "skipped", 12: "current" }),
      "with the PR open",
    );
  });
});
