import {
  answer,
  answerGate,
  answerText,
  bgStarts,
  changeFlow,
  fakeRecorded,
  history,
  liveBatch,
  readStore as store,
  select,
  iterationOf,
  newBatch,
  waitAtRest,
  waitForGate,
  waitForItem,
  waitInPage,
  waitUntil,
} from "../support.mjs";

// Plan 2C Task 12, Done-when 7 on the fakes: the agents board (`fixtures/github-agents/`), the
// fake `claude`'s agents set (`fixtures/claude-agents/`) and the agents Setup and flows
// (`scenarios.mjs`, `AGENTS_SETUP`, `AGENTS_FLOWS`). Its seven Todo Items dispatch by number: acme-demo-5
// (the blocker, a plain Worker: `workers/gh-5.json`), acme-demo-6 (`dependsOn: [5]`), acme-demo-7
// and acme-demo-9 (`design: needed`), acme-api-8 (moved to the Research flow, D5: its research session and REPORT card), acme-demo-11 (a Worker
// whose `BLOCKED:` names acme/api) and acme-demo-12.
// The write guard's half is `agents-guard.e2e.mjs`.


/** The route `choice`'s Generate option, and the evidence of the Agents' Questions (`domain::design`, `domain::handoff`, `domain::hold`). */
const GENERATE = "Generate 3 to 5 proposals";
const ROUTE = "the rating says the issue needs a design";
const PICK = "the design Agent's proposals";
const PROPOSAL = "On Hold proposal";

/** The Design artifact of `fixtures/claude-agents/workers/gh-7-design.json`'s rounds: the pick's `link` (issue #26). */
const ARTIFACT = "https://example.test/designs/gh-7";

/** The artboards of `gh-7-design.json`'s first start, as the pick's options (2C-U9, issue #26). */
const PROPOSALS = ["Sections with a side index", "Cards per setting", "One long form with anchors"];

/** The pick's last option, after the proposals: a new round from the user's `Revise: <feedback>` (issue #3). */
const REVISE = "New proposals (answer Revise: <your feedback>)";

/** The artboards of `gh-7-design.json`'s second start, after a `Revise:` answer (issue #3), in the same artifact. */
const ROUND_2 = ["Dense table", "Dense table with a side index"];

/** The Worker and Agent turns end within a poll of the agents list (`AGENTS_POLL`, 15 s), and Items queue for a slot. */
const WORKER_WAIT = 60_000;

/** The answered Question ids of the inbox. */
function answered() {
  return new Set(Object.values(store().inbox).filter((doc) => doc.doneAt && doc.question).map((doc) => doc.question));
}

/** The open Questions of Item `item` whose evidence starts with `evidence`, as `[id, question]`. */
function openQuestions(item, evidence) {
  const taken = answered();
  return Object.entries(store().hud.questions ?? {}).filter(
    ([id, question]) => question.item === item && question.evidence?.startsWith(evidence) && !taken.has(id),
  );
}

/** Waits for the one open Question of Item `item` whose evidence starts with `evidence`; resolves with `[id, question]`. */
function waitForQuestion(item, evidence, { timeout = WORKER_WAIT } = {}) {
  return waitUntil(() => openQuestions(item, evidence).length === 1 && openQuestions(item, evidence)[0], {
    timeout,
    message: `the ${JSON.stringify(evidence)} Question on ${item}`,
  }).catch((error) => {
    throw new Error(`${error.message}; ${item} is ${JSON.stringify(store().hud.items?.[item])}`);
  });
}

/** The operation names of the mutations the fake GitHub applied, in order. */
async function mutationNames() {
  return (await fakeRecorded()).mutations.map((mutation) => mutation.operationName);
}

/** Waits until the card of Question `id` shows `text` as one paragraph, as written (`Card.Draft` keeps the line breaks). */
function expectCardText(id, text) {
  return waitInPage(
    (question, wanted) => [...(document.querySelector(`[data-testid='question-${question}']`)?.querySelectorAll("p") ?? [])].some((p) => p.textContent === wanted),
    [id, text],
    { message: `the card of ${id} showing ${JSON.stringify(text)}` },
  );
}

/** The option buttons' texts of the card of Question `id`, in order. */
function cardOptions(id) {
  return browser.execute(
    (question) => [...document.querySelectorAll(`[data-testid='question-${question}'] [data-action='answer'][data-option]`)].map((button) => button.textContent),
    id,
  );
}

/** The hrefs of the selected Item's panel links (`Links`). */
function panelLinks() {
  return browser.execute(() => [...document.querySelectorAll(".links a[href]")].map((link) => link.getAttribute("href")));
}

/** `--bg`'s flags of the one start the fake `claude` logged for `name`. */
function startFlags(name) {
  return bgStarts(name)[0].argv.slice(1);
}

describe("the Agents in the app: the research session and design Agents and the On Hold proposals on the agents board (Done-when 7)", () => {
  // Max starts 6: gh-5, gh-7-design, gh-8-cause, gh-9-design (its `BLOCKED:` blocks at once, no
  // escalation step: the user's ruling of 2026-11-15), gh-11, and gh-7 after the pick.
  it("starts acme/7 with 4 agents at once: its start card lists #8, which waits for the Start's research session", async () => {
    const started = await newBatch(iterationOf("acme/7"), { agentsAtOnce: 4 });
    expect(started).not.toHaveProperty("agentsAtOnce");
    const gate = await waitForGate();

    // The start card lists #8 on its own Tier. User-flow P4 (D5): the hand-off is the Research flow's, which the user
    // picks before the start (the engine's `run_workers` does the same). That a cause Agent comes first is the Item's
    // `next` (the old gate's plan line went with the plan, P3 Task 4), and its `--bg` line is read after the Start.
    expect(store().hud.questions[gate].rows.find((row) => row.item === "acme-api-8")).toMatchObject({ tier: "c2/high" });
    await changeFlow("acme-api-8", "research");
    await waitForItem("acme-api-8", (item) => item.next === "research: waits for the gate", { message: "acme-api-8's research waiting for the gate" });
    expect(bgStarts("gh-8-cause")).toHaveLength(0);
  });

  it("asks the route of acme-demo-7 and acme-demo-9 before the gate; Generate waits for the gate's Yes", async () => {
    for (const id of ["acme-demo-7", "acme-demo-9"]) {
      const [route, question] = await waitForQuestion(id, ROUTE);
      expect(question.options[0]).toBe(GENERATE);
      await select(id);

      expect((await answer(route, GENERATE)).note).toBeNull();

      await waitForItem(id, (item) => item.next === "design: waits for the gate", { message: `${id} waiting for the gate` });
    }
    expect(bgStarts("gh-7-design")).toHaveLength(0);
  });

  it("asks acme-demo-6's On Hold proposal with its draft; Yes links #5, moves the card and comments on the fake: On Hold until #5", async () => {
    const [id, proposal] = await waitForQuestion("acme-demo-6", PROPOSAL);
    expect(proposal.question).toBe("Show the new payment methods: put #6 On Hold until #5?");
    expect(proposal.options).toEqual(["Yes", "No"]);
    await select("acme-demo-6");
    await expectCardText(id, proposal.draft);
    expect(await mutationNames()).toEqual([]);

    await answer(id, "Yes");

    const held = await waitForItem("acme-demo-6", (item) => item.next === "On Hold until #5", { message: "acme-demo-6 On Hold until #5" });
    expect(held.class).toBe("blocked");
    const { mutations } = await fakeRecorded();
    expect(mutations.map((mutation) => mutation.operationName)).toEqual(["LinkBlocker", "MoveStatus", "AddComment"]);
    expect(mutations[0].variables).toMatchObject({ issueId: "I_acme_demo_6", blockingIssueId: "I_acme_demo_5" });
    expect(mutations[2].variables.body).toBe(`${proposal.draft}\n\n<!-- jarvis: on hold -->`);
    expect(history("acme-demo-6")).toContain("linked #5");
    expect(history("acme-demo-6")).toContain("commented on #6");
  });

  it("the gate's Yes starts the research session gh-8-cause and the design Agent gh-7-design on opus/medium, not the Items' own Workers", async () => {
    await answerGate("start");

    await waitUntil(() => bgStarts("gh-8-cause").length === 1 && bgStarts("gh-7-design").length === 1, {
      message: "gh-8-cause and gh-7-design started",
    });
    for (const name of ["gh-8-cause", "gh-7-design"]) {
      // The advisor off and the effort pinned in the session's settings (U13, Task 6b), and the
      // push lock (P1 Task 8): an Agent cannot push or use `gh` either.
      const flags = startFlags(name);
      const at = flags.indexOf("--settings");
      expect([...flags.slice(0, at + 1), ...flags.slice(at + 2)]).toEqual(["--bg", "--name", name, "--worktree", name, "--model", "opus", "--effort", "medium", "--settings", "--permission-mode", "auto"]);
      const settings = JSON.parse(flags[at + 1]);
      expect(settings.env).toMatchObject({ CLAUDE_CODE_DISABLE_ADVISOR_TOOL: "1", CLAUDE_CODE_EFFORT_LEVEL: "medium", GIT_CONFIG_COUNT: "5", GH_TOKEN: "" });
      expect(settings.permissions.deny).toContain("Bash(git push:*)");
    }
    expect(bgStarts("gh-8-cause")[0].stdin.startsWith("Research the question of item #8 in acme/api.")).toBe(true);
    expect(bgStarts("gh-7-design")[0].stdin.startsWith("Draw 3 to 5 design proposals for GitHub issue #7 in acme/demo")).toBe(true);
    expect(bgStarts("gh-8")).toHaveLength(0);
    expect(bgStarts("gh-7")).toHaveLength(0);
    expect(bgStarts("gh-6")).toHaveLength(0);
    expect(liveBatch().state).toBe("open");
  });

  it("the gate's Yes claims acme-demo-5 for its Worker gh-5 (spec §9.1): already assigned, its card moved to In Progress; the Agents claim nothing", async () => {
    const claimed = await waitForItem("acme-demo-5", () => history("acme-demo-5").includes("moved to In Progress"), {
      message: "acme-demo-5's card moved to In Progress",
    });

    // The claim is the start's own step: gh-5 starts on it (its quick turn may have opened its PR by now).
    expect(Object.values(claimed.history).some((line) => line.startsWith("worker gh-5 started"))).toBe(true);
    expect(history("acme-demo-5")).toContain("already assigned to acme-demo");
    const { mutations } = await fakeRecorded();
    // The agents board assigns every issue to the viewer: no AddAssignees. After the On Hold
    // writes of #6 comes the claim's move of #5's card; an Agent's start moves no card.
    expect(mutations.filter((mutation) => mutation.operationName === "AddAssignees")).toEqual([]);
    expect(mutations.slice(0, 4).map((mutation) => mutation.operationName)).toEqual(["LinkBlocker", "MoveStatus", "AddComment", "MoveStatus"]);
    expect(mutations[3].variables.itemId).toBe("PVTI_acme7_demo_5");
    const moved = mutations.filter((mutation) => mutation.operationName === "MoveStatus").map((mutation) => mutation.variables.itemId);
    for (const card of ["PVTI_acme7_api_8", "PVTI_acme7_demo_7", "PVTI_acme7_demo_9"]) {
      expect(moved).not.toContain(card);
    }
  });

  it("the research session's REPORT: done asks #8's REPORT card; Post as a comment comments once, and Done ends the Item with no PR", async () => {
    const id = "acme-api-8-report";
    const report = await waitUntil(() => store().hud.questions?.[id]?.kind === "report" && store().hud.questions[id], { timeout: WORKER_WAIT, message: "#8's REPORT card" });
    expect(report.evidence).toContain("src/cards/store.ts:88");
    expect(report.text.endsWith("<!-- jarvis: research -->")).toBe(true);
    await select("acme-api-8");
    const card = `[data-testid='question-${id}']`;
    await waitAtRest(card);

    // Post as a comment shows the comment first; Yes, post it writes it once, and the card is asked again (R23).
    await $(`${card} [data-action='report-comment']`).click();
    await $(`${card} [data-action='report-post']`).click();
    await waitUntil(() => store().hud.questions?.[id]?.posted === true, { timeout: 30_000, message: "#8's report posted" });
    const comments = (await fakeRecorded()).mutations.filter((mutation) => mutation.operationName === "AddComment" && mutation.variables.subjectId === "I_acme_api_8");
    expect(comments).toHaveLength(1);
    expect(comments[0].variables.body).toBe(report.text);

    await waitAtRest(card);
    await $(`${card} [data-action='report-done']`).click();
    const done = await waitForItem("acme-api-8", (item) => item.class === "done", { message: "acme-api-8 done" });
    expect(done.pr ?? null).toBeNull();
    // Research makes no push, PR, Checks or review (D7), and no Worker of its own.
    expect(bgStarts("gh-8")).toHaveLength(0);
  });

  it("acme-api-8 stays done after the next probe of the board, which its own comment changed (Review Focus 2)", async function () {
    // The poll probes at most once a minute (`MIN_POLL`; 3 s in the e2e app), and the probe after the next one shows
    // the first one's reaction landed (the poll does one thing at a time): up to two intervals.
    this.timeout(200_000);
    const probes = async () => (await fakeRecorded()).operations.filter((operation) => operation === "ProbeProject").length;
    const before = await probes();

    await waitUntil(async () => (await probes()) >= before + 2, { timeout: 170_000, interval: 1_000, message: "two more ProbeProject calls" });

    const item = store().hud.items["acme-api-8"];
    expect(item.class).toBe("done");
    expect(bgStarts("gh-8-cause")).toHaveLength(1);
    expect(bgStarts("gh-8")).toHaveLength(0);
    const comments = (await fakeRecorded()).mutations.filter((mutation) => mutation.operationName === "AddComment" && mutation.variables.subjectId === "I_acme_api_8");
    expect(comments).toHaveLength(1);
  });

  it("the design Agent of acme-demo-9 ends BLOCKED: the Item blocks no proposals with its reason at once", async () => {
    const item = await waitForItem("acme-demo-9", (candidate) => candidate.next?.startsWith("no proposals: "), {
      timeout: WORKER_WAIT,
      message: "acme-demo-9 blocked with no proposals",
    });

    expect([item.class, item.next]).toEqual(["blocked", "no proposals: the Artifact tool is not available"]);
    // The user's ruling of 2026-11-15: an Agent's `BLOCKED:` blocks at once, no paid second start.
    expect(bgStarts("gh-9-design")).toHaveLength(1);
    expect(bgStarts("gh-9")).toHaveLength(0);
  });

  it("gh-11's BLOCKED: names acme/api: its proposal opens an issue there, and Yes creates it, links it, moves the card and comments", async () => {
    const [id, proposal] = await waitForQuestion("acme-demo-11", PROPOSAL);
    expect(proposal.question).toBe("Export the reports as CSV: put #11 On Hold and open an issue in acme/api?");
    await select("acme-demo-11");
    await expectCardText(id, proposal.draft);
    const before = (await fakeRecorded()).mutations.length;

    await answer(id, "Yes");

    const held = await waitForItem("acme-demo-11", (item) => item.next?.startsWith("On Hold until acme/api#"), {
      message: "acme-demo-11 On Hold until the new acme/api issue",
    });
    expect(held.class).toBe("blocked");
    const mutations = (await fakeRecorded()).mutations.slice(before);
    expect(mutations.map((mutation) => mutation.operationName)).toEqual(["CreateIssue", "LinkBlocker", "MoveStatus", "AddComment"]);
    expect(mutations[0].variables).toMatchObject({ repositoryId: "R_acme_api", title: "Blocks acme/demo#11: the auth service returns 500 on login" });
    expect(history("acme-demo-11").some((line) => /^opened #\d+ in acme\/api$/.test(line))).toBe(true);
  });

  it("the design Agent's artboards ask the pick under the artifact's one link, and the Item panel links it; a Revise: runs gh-7-design again on the same artifact, whose pick names round 2; its pick starts gh-7 with the artboard, whose READY: the engine publishes: in-review", async () => {
    const [id, pick] = await waitForQuestion("acme-demo-7", PICK);
    expect([pick.link, pick.options]).toEqual([ARTIFACT, [...PROPOSALS, REVISE]]);
    await select("acme-demo-7");
    // Each option row reads its letter, then the option (`OptionRow`).
    await waitUntil(
      async () => {
        const shown = await cardOptions(id);
        return shown.length === pick.options.length && pick.options.every((option, at) => shown[at].endsWith(option));
      },
      { message: `the options of ${id}` },
    ).catch(async (error) => {
      throw new Error(`${error.message}; the card shows ${JSON.stringify(await cardOptions(id))}`);
    });
    // Issue #26: the card shows the artifact's link once, above the artboards.
    await waitInPage(
      (question, url) => document.querySelectorAll(`[data-testid='question-${question}'] a[href='${url}']`).length === 1,
      [id, ARTIFACT],
      { message: `${id} linking its Design artifact once` },
    );
    const links = await waitUntil(async () => {
      const shown = await panelLinks();
      return shown.includes(ARTIFACT) && shown;
    }, { message: "acme-demo-7's panel linking the Design artifact" });
    expect(links).toContain("https://github.com/acme/demo/issues/7");
    expect(history("acme-demo-7")).toContain("design: 3 proposals");

    // Issue #3: the free answer `Revise: <feedback>` starts the design Agent again with round 1 and the feedback;
    // its proposals ask the pick of round 2, whose card names its round.
    expect((await answerText(id, "Revise: denser table, no cards")).note).toBeNull();
    const [again, second] = await waitForQuestion("acme-demo-7", PICK);
    expect([again === id, second.round, second.link, second.options]).toEqual([false, 2, ARTIFACT, [...ROUND_2, REVISE]]);
    expect(bgStarts("gh-7-design")).toHaveLength(2);
    expect(bgStarts("gh-7-design")[1].stdin).toContain(
      `Round 1's artboards in the Design artifact ${ARTIFACT}, which the owner did not pick:\n${PROPOSALS.join("\n")}\nThe owner's feedback on round 1 (the new proposals follow it): denser table, no cards`,
    );
    expect(bgStarts("gh-7-design")[1].stdin).toContain(`Your Design artifact: ${ARTIFACT}, the one of the earlier rounds: add this round's artboards to it`);
    await waitInPage(
      (question) => document.querySelector(`[data-testid='question-${question}']`)?.firstElementChild?.firstElementChild?.textContent?.endsWith(" · round 2") === true,
      [again],
      { message: `the head of ${again} naming round 2` },
    );
    expect(history("acme-demo-7")).toContain("design: 2 proposals, round 2");

    expect((await answer(again, ROUND_2[0])).note).toBeNull();

    await waitUntil(() => bgStarts("gh-7").length === 1, { timeout: WORKER_WAIT, message: "gh-7 started" });
    expect(bgStarts("gh-7")[0].stdin).toContain(`Design: ${ARTIFACT}, its artboard "Dense table".`);
    const item = await waitForItem("acme-demo-7", (candidate) => candidate.class === "in-review", { timeout: WORKER_WAIT, message: "acme-demo-7 in review" });
    // The engine opened the PR (user-flow P1 Task 10): the fake GitHub's next number.
    const number = item.pr?.number;
    expect(history("acme-demo-7")).toContain(`PR #${number} opened: https://github.com/acme/demo/pull/${number}`);
    expect(bgStarts("gh-7-design")).toHaveLength(2);
  });
});
