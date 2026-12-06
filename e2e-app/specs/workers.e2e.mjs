import { readFileSync, realpathSync } from "node:fs";
import { join } from "node:path";
import {
  answer,
  batchOf,
  cardItems,
  approve,
  bgStarts,
  fakeRecorded,
  history,
  iterationOf,
  liveBatch,
  message,
  newBatch,
  passQa,
  pressStart,
  readStore as store,
  relaunchEngine,
  resumes,
  select,
  startCards,
  waitForGate,
  waitForItem,
  waitUntil,
} from "../support.mjs";

/**
 * The Items the start card lists once acme/demo is trusted (`domain::gate`, board 4.4), in its order: the In Progress
 * cards (they resume on the user's message), the `todo` Items (acme-api-5 too: no rating cap since user-flow P3; it
 * waits for a free place), and acme-demo-19, whose PR #42 its Start lets the app follow (Plan 3A).
 */
const ROWS = ["acme-demo-22", "acme-demo-20", "acme-demo-17", "acme-api-5", "acme-demo-19"];

/** gh-17's start, as the fake `claude` logged it (`worker::start_argv`): its name, worktree and Tier. */
const GH_17 = ["--bg", "--name", "gh-17", "--worktree", "gh-17", "--model", "sonnet", "--effort", "high"];

/** The second batch's source: acme/demo#101, open and on no board, so no Item of the first batch. */
const SECOND = { type: "list", refs: ["acme/demo#101"] };

/** The branch the fake `claude`'s `--worktree gh-17` makes in the clone, which the engine pushes (user-flow P1 Task 10). */
const BRANCH = "worktree-gh-17";

/** The `QA:` line gh-17's copy ends its turn on after the Allow (`fixtures/claude-relay/workers/gh-17.json`). */
/** The engine's QA server's line (bounded resources Task 11): on gh-17's own port, in its worktree. */
const QA_LINE = /^QA: http:\/\/localhost:\d+\/ @ b6621c6$/;

/** The Bash call gh-17's first 20 s turn ends on (`fixtures/claude-relay/workers/gh-17.json`). */
const COMMAND = "npm install --save-exact left-pad";

/** The message the spec sends gh-17 once its PR is open, and the reply's line in the history. */
const MESSAGE = "Also add a changelog line.";
const REPLY_LINE = "gh-17: Added the changelog line.";

/** acme-demo-17's rating Questions and the options the spec picks (`fixtures/claude/acme-demo-17.json`). */
const RATING_ANSWERS = [
  ["acme-demo-17-1", "Keep them"],
  ["acme-demo-17-2", "UTC"],
];

/** acme/demo's clone, as the trust key and the Question name it: its canonical path. */
function demoClone() {
  const roots = JSON.parse(process.env.JARVIS_E2E_CLONE_ROOTS);
  return realpathSync(join(roots["acme/demo"], "demo"));
}

/** The session's `claude` config `.claude.json` (`wdio.conf.mjs`), parsed. */
function claudeSettings() {
  return JSON.parse(readFileSync(join(process.env.JARVIS_E2E_CLAUDE_CONFIG, ".claude.json"), "utf8"));
}

/** The trust `confirm`s (`domain::repo_asks::trust_question`, asked only when the engine's own write fails), as `[id, question]`. */
function trustQuestions() {
  return Object.entries(store().hud.questions ?? {}).filter(([, question]) => question.question?.startsWith("Trust "));
}

/** The open Questions of `kind` on Item `item`, as `[id, question]`. */
function openQuestions(kind, item) {
  const answered = new Set(Object.values(store().inbox).filter((doc) => doc.doneAt && doc.question).map((doc) => doc.question));
  return Object.entries(store().hud.questions ?? {}).filter(
    ([id, question]) => question.kind === kind && question.item === item && !answered.has(id),
  );
}

/** Waits for the one open Question of `kind` on Item `item`, and resolves with `[id, question]`. */
function waitForQuestion(kind, item, { timeout = 60_000 } = {}) {
  return waitUntil(() => openQuestions(kind, item).length === 1 && openQuestions(kind, item)[0], {
    timeout,
    message: `the ${kind} Question on ${item}`,
  });
}

describe("Workers in the app: Start to a Worker on acme/7, the trust write, a relaunch, an Allow, the QA, the engine's PR, a message, a second batch", () => {
  let workerId;
  let permission;

  it("asks no trust card for acme/demo's clone and writes no key before the start card's Start, beside the rating Questions (spec §9.1)", async () => {
    await newBatch(iterationOf("acme/7"), { agentsAtOnce: 1 });

    // Ruling T6: the trust entry is a grant, written at the first start, so not before the Start.
    expect(claudeSettings().projects?.[demoClone()]?.hasTrustDialogAccepted).not.toBe(true);
    expect(trustQuestions()).toEqual([]);
    expect(Object.values(store().hud.questions).filter((question) => question.question?.startsWith("Who reviews "))).toEqual([]);
    // Beside the rating Questions (Done when 3): acme-demo-17's are open.
    expect(Object.keys(store().hud.questions).some((id) => id.startsWith("acme-demo-17-"))).toBe(true);
  });

  it("the start card's Start starts gh-17, its rating Questions answered: its hex shows a working Worker, and the fake's log one --bg", async () => {
    // An Item with an open Question is held at the dispatch ("waits for your answer"): its
    // rating Questions (`fixtures/claude/acme-demo-17.json`) are answered first, on its card.
    await select("acme-demo-17");
    for (const [id, option] of RATING_ANSWERS) {
      expect((await answer(id, option)).note).toBeNull();
    }
    const gate = await waitForGate({ items: ROWS });

    await pressStart(gate, "start");

    await waitUntil(() => claudeSettings().projects?.[demoClone()]?.hasTrustDialogAccepted === true, {
      message: "the trust key the Start wrote in the fake's .claude.json",
    });

    const item = await waitForItem("acme-demo-17", (candidate) => typeof candidate.worker?.id === "string", {
      message: "acme-demo-17's Worker",
    });
    expect(item.worker.state).toBe("working");
    // The repository runs a dev server (user-flow P1 Ruling R28: the QA needs one), so the start names its port.
    expect(history("acme-demo-17").some((line) => line.startsWith("worker gh-17 started"))).toBe(true);
    workerId = item.worker.id;
    await expect($("[data-testid='hex-acme-demo-17']")).toBeDisplayed();
    expect(liveBatch().state).toBe("open");
    expect(bgStarts("gh-17")).toHaveLength(1);
    const { argv } = bgStarts("gh-17")[0];
    expect(argv.slice(argv.indexOf("--bg"), argv.indexOf("--bg") + GH_17.length)).toEqual(GH_17);
    // Safe auto, the default permission mode (P2).
    expect(argv[argv.indexOf("--permission-mode") + 1]).toBe("auto");
    expect(resumes("gh-17")).toHaveLength(0);
    // One agent at once in this batch: acme-api-5 waits for gh-17's place.
    expect(bgStarts("gh-5")).toHaveLength(0);
  });

  it("the Start claims acme/demo#17: one AddAssignees of the viewer on the fake, and the history line (spec §9.1)", async () => {
    // The recorded #17 has no assignee; the e2e Setup names no board, so no card moves.
    await waitForItem("acme-demo-17", () => history("acme-demo-17").includes("assigned acme-demo"), {
      message: "acme-demo-17's claim line",
    });

    const { mutations } = await fakeRecorded();
    const assigns = mutations.filter((mutation) => mutation.operationName === "AddAssignees");
    expect(assigns).toHaveLength(1);
    expect(assigns[0].variables).toEqual({ assignableId: "I_acme_demo_17", assigneeIds: ["U_acme-demo"] });
    expect(mutations.filter((mutation) => mutation.operationName === "MoveStatus")).toEqual([]);
  });

  it("a relaunch while gh-17's turn runs keeps the Worker the Item's, with no second --bg (Done when 4)", async () => {
    // gh-17's first turn is 20 s: it has not reached its pending call yet.
    expect(store().hud.items["acme-demo-17"].pr ?? null).toBeNull();
    expect(openQuestions("permission", "acme-demo-17")).toEqual([]);

    await relaunchEngine();

    const item = await waitForItem("acme-demo-17", (candidate) => candidate.worker?.id === workerId, {
      message: "acme-demo-17's Worker after the relaunch",
    });
    expect(item.worker.state).toBe("working");
    expect(bgStarts("gh-17")).toHaveLength(1);
    expect(resumes("gh-17")).toHaveLength(0);
  });

  it("gh-17's turn ends on a pending Bash call: a permission card names the command, the tool and gh-17", async () => {
    const [id, question] = await waitForQuestion("permission", "acme-demo-17");

    expect([question.tool, question.command, question.agent]).toEqual(["Bash", COMMAND, "gh-17"]);
    await select("acme-demo-17");
    await expect($(`[data-testid='question-${id}'] [data-action='approve'][data-decision='allow']`)).toBeDisplayed();
    expect(resumes("gh-17")).toHaveLength(0);
    permission = id;
  });

  it("Allow resumes a copy with --allowedTools and --: the note, the Item's new Worker id, one --resume in the log", async () => {
    const taken = await approve(permission, "allow");

    expect(taken.note).toBe("allowed, gh-17 resumed");
    const item = await waitForItem("acme-demo-17", (candidate) => typeof candidate.worker?.id === "string" && candidate.worker.id !== workerId, {
      message: "acme-demo-17's Worker the Allow's copy",
    });
    const relays = resumes("gh-17");
    expect(relays).toHaveLength(1);
    const { argv, stdin } = relays[0];
    const rule = argv.indexOf("--allowedTools");
    expect(rule).toBeGreaterThan(-1);
    expect(argv.slice(rule, rule + 3)).toEqual(["--allowedTools", `Bash(${COMMAND})`, "--"]);
    expect(stdin).toContain(COMMAND);
    expect(bgStarts("gh-17")).toHaveLength(1);
    workerId = item.worker.id;
  });

  it("the engine's QA: line asks the qa card: 2 tests, round 1, and the Item waits for your QA", async () => {
    const [id, question] = await waitForQuestion("qa", "acme-demo-17");

    expect(question.tests.map((test) => test.id)).toEqual(["QA1", "QA2"]);
    expect(question.round).toBe(1);
    const item = await waitForItem("acme-demo-17", (candidate) => candidate.next === "waits for your QA", {
      message: "acme-demo-17 waiting for the QA",
    });
    // The copy's `READY:` (its reply writes the Worker's last line, Ruling 2B-P15), the checks (none set),
    // then the engine's QA server in its worktree (bounded resources Task 11: no `qa-serve:` resume).
    expect(history("acme-demo-17")).toContain("gh-17: READY: b6621c6");
    expect(resumes("gh-17").filter(({ stdin }) => (stdin ?? "").startsWith("qa-serve:"))).toEqual([]);
    expect(history("acme-demo-17").some((line) => QA_LINE.test(line))).toBe(true);
    workerId = item.worker.id;

    await select("acme-demo-17");
    const taken = await passQa(id);

    expect(taken.note).toBe("sent to gh-17");
    const relays = await waitUntil(() => resumes("gh-17").length === 2 && resumes("gh-17"), { message: "the qa: resume" });
    expect(relays[1].stdin.startsWith("qa: pass")).toBe(true);
    expect(relays[1].argv).not.toContain("--allowedTools");
  });

  it("its READY: after the QA pass: the engine pushes gh-17's branch, opens its PR and asks reviewer-a; the Item is in review (Done when 1, P1 Task 10)", async () => {
    const item = await waitForItem("acme-demo-17", (candidate) => candidate.class === "in-review", {
      timeout: 60_000,
      message: "acme-demo-17 in review",
    });

    const number = item.pr?.number;
    const url = `https://github.com/acme/demo/pull/${number}`;
    expect(history("acme-demo-17")).toContain(`PR #${number} opened: ${url}`);
    expect(history("acme-demo-17").some((line) => line.startsWith(`pushed ${BRANCH} at `))).toBe(true);
    expect(history("acme-demo-17")).toContain("requested @reviewer-a");
    const { mutations } = await fakeRecorded();
    const creates = mutations.filter((mutation) => mutation.operationName === "CreatePullRequest");
    expect(creates).toHaveLength(1);
    const { headRefName, baseRefName, draft, body } = creates[0].variables;
    expect([headRefName, baseRefName, draft]).toEqual([BRANCH, "main", false]);
    // The agent's text, the issue it closes, then the QA results (the relayed `qa: pass`).
    expect(body).toContain("Closes #17");
    expect(body).toContain("## Manual QA");
    // By login (Ruling R33): the Setup's reviewer; the rating asks no Copilot here.
    const asks = mutations.filter((mutation) => mutation.operationName === "RequestReviewsByLogin");
    expect(asks).toHaveLength(1);
    expect([asks[0].variables.userLogins, asks[0].variables.botLogins]).toEqual([["reviewer-a"], []]);
    // The e2e Setup names no board: no card moves to the review word.
    expect(mutations.filter((mutation) => mutation.operationName === "MoveStatus")).toEqual([]);
    // The `qa:` relay is a named copy with the push lock, as every resume (P1 Task 8): the
    // Item follows the copy's new id.
    expect(typeof item.worker?.id).toBe("string");
    expect(item.worker?.id).not.toBe(workerId);
    expect(bgStarts("gh-17")).toHaveLength(1);
    expect(resumes("gh-17")).toHaveLength(2);
    expect(resumes("gh-17")[1].argv).toContain("--name");
  });

  it("a message to gh-17 resumes it, and its reply is the history's line (Done when 5)", async () => {
    await select("acme-demo-17");
    const taken = await message("acme-demo-17", MESSAGE);

    expect(taken.note).toBe("resumed gh-17");
    const item = await waitForItem("acme-demo-17", (candidate) => Object.values(candidate.history ?? {}).includes(REPLY_LINE), {
      message: `acme-demo-17's history line ${JSON.stringify(REPLY_LINE)}`,
    });
    expect(item.class).toBe("in-review");
    const relays = resumes("gh-17");
    expect(relays).toHaveLength(3);
    expect(relays[2].stdin).toContain(MESSAGE);
    expect(bgStarts("gh-17")).toHaveLength(1);
  });

  it("a second batch beside the open one asks no trust card: acme/demo's trust key was written at the first start (P3 Task 3)", async () => {
    const first = liveBatch().id;

    const second = await newBatch(SECOND, { agentsAtOnce: 1 });

    expect(second.batch).not.toBe(first);
    expect(batchOf(first).state).toBe("open");
    expect(cardItems(startCards(second.batch)[0][1])).toEqual(["acme-demo-101"]);
    expect(trustQuestions()).toEqual([]);
  });
});
