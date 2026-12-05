import { answer, liveBatch, claudeLog, engineLogLines, fakeRecorded, fakeScenario, history, readStore as store, iterationOf, newBatch, waitForGate, waitForItem, waitUntil, pressStart } from "../support.mjs";

// Plan 3B Task 13 (U18, 3B-U2): `prs.e2e.mjs`'s board under `--write-guard`. Past the gate's Yes the
// Run goes on and each step it would take is one "would …" line: a Worker's fix, a merge, an
// umbrella's close, the merge a "Merge now" allowed. The fake `claude` starts no Worker and the fake GitHub applies no mutation; the
// engine's log holds each mutation the client held.

/** The engine's log line for each mutation the guard held (`github::client`). */
const HELD = "write guard: the mutation was not sent";

/** The actor's refusal of a Worker's work under the guard: a rule bug, never logged here. */
const REFUSED = "a rule handed a Worker's work under the write guard";

/** PR #31's head in the fixture, as a line names it. */
const HEAD12_31 = "31".repeat(6);

/** The held review fix on PR #31 (`guard::would_send`), before its fact's time. */
const WOULD_FIX = `would send fix: review @ ${HEAD12_31}`;

/** The umbrella's close `confirm` (`domain::umbrella::close_confirm`), and its held line. */
const CLOSE_23 = "Close umbrella #23?";
const WOULD_CLOSE_23 = "would close umbrella #23";

/** PR #37's head in the fixture, as a line names it; MERGE? on it (`domain::pr_merge::confirm_choice`) and its held merge. */
const HEAD12_37 = "37".repeat(6);
const MERGE_37 = "Merge #37?";
const WOULD_MERGE_37 = `would merge #37 @ ${HEAD12_37}`;

/** The leads of the would lines this Run writes, with the mutations each held. An umbrella's close is its comment, then its close. */
const HELD_BY_LINE = {
  "would resolve ": ["ResolveReviewThread"],
  "would ask Copilot": ["RequestReviews"],
  "would send fix: ": [],
  "would close umbrella ": ["AddComment", "CloseIssue"],
  // Issue #42: an umbrella's close moves its card to Done with it.
  "would move to ": ["MoveStatus"],
  // Issue #44: a card's catch-up of a move its claim or its PR missed.
  "would move card to ": ["MoveStatus"],
  "would merge ": ["MergePullRequest"],
  // Issue #32: a red check on the PR's text is an edit of the PR, and an opened PR is assigned and joins its project.
  "would edit PR ": ["UpdatePullRequest"],
  "would assign you to the PR": ["AddAssignees"],
  "would add the PR to the issue's project": ["AddProjectItem"],
  "would ask the Worker for its PR text": [],
  // Issue #67: the QA card's Run automated QA, a paid call on the Item's machine, no GitHub mutation.
  "would run automated QA": [],
  // Issue #37: a split card's Yes, the user's part of a blocked Item as a sub-issue.
  "would open your part as a sub-issue of ": ["CreateIssue"],
  "would link the sub-issue to ": ["AddSubIssue"],
  "would add the sub-issue to the project": ["AddProjectItem"],
  "would set the sub-issue's iteration": ["SetIteration"],
  "would set the sub-issue's Status to ": ["MoveStatus"],
};

/** A fake change past the Yes is seen at the next probe (`MIN_POLL`, a minute; the e2e app polls every 3 s), and its read lands right after. */
const PROBE_WAIT = 100_000;

/** The "would …" lines of every Item, as `<Item>: <line>`. */
function wouldLines() {
  return Object.entries(store().hud.items).flatMap(([id, item]) =>
    Object.values(item.history ?? {})
      .filter((line) => line.startsWith("would "))
      .map((line) => `${id}: ${line}`),
  );
}

/** How many times the fake GitHub answered the operation `name`. */
async function asked(name) {
  return (await fakeRecorded()).operations.filter((operation) => operation === name).length;
}

/** The operation of each mutation the guard held, from the engine's log. */
function heldOperations() {
  return engineLogLines()
    .filter((line) => line.includes(HELD))
    .map((line) => /operation="?([A-Za-z]+)/.exec(line)?.[1] ?? line);
}

/** The mutations each line of a write the client held stands for (`work/writes`); a Worker's held step has none. */
function mutationsOf(line) {
  const of = Object.entries(HELD_BY_LINE).find(([lead]) => line.includes(`: ${lead}`));
  if (!of) {
    throw new Error(`no mutations named for the would line ${JSON.stringify(line)}`);
  }
  return of[1];
}

/** Whether the store's batch is still open: never closed under the guard. */
function runIsOn() {
  return liveBatch()?.state === "open";
}

describe("following PRs under the write guard: each step is one would line, nothing starts and nothing lands (U18)", () => {
  it("the gate's Yes leaves the Run on, with no note", async function () {
    this.timeout(90_000);
    await newBatch(iterationOf("acme/7"), { agentsAtOnce: 2 });
    expect(engineLogLines().some((line) => line.includes("github dev seams"))).toBe(true);
    const gate = await waitForGate();

    const taken = await pressStart(gate, "start");

    expect(taken.note).toBeNull();
    await waitUntil(runIsOn, { message: "the batch open" });
  });

  it("a thread on #31 gives one would-send-fix line on #21, still one after two probes that read it again", async function () {
    this.timeout(3 * PROBE_WAIT + 30_000);
    // The Yes's own read of #31 first: it sees the thread only if it comes after, so a probe reads it.
    await waitForItem("acme-demo-21", (item) => Object.values(item.history ?? {}).some((line) => line.startsWith("would resolve ")), {
      timeout: PROBE_WAIT,
      message: "the Yes's read of #31",
    });
    await fakeScenario({ control: "addThread", repo: "acme/demo", number: 31, login: "reviewer-a" });

    await waitForItem("acme-demo-21", (item) => Object.values(item.history ?? {}).some((line) => line.startsWith(WOULD_FIX)), {
      timeout: PROBE_WAIT,
      message: "the held review fix on #21",
    });

    // The same approval again moves the PR's `updatedAt` and no fact of the fix: the next probe reads #31 again.
    const reads = await asked("PrFacts");
    const probes = await asked("ProbeProject");
    await fakeScenario({ control: "addReview", repo: "acme/demo", number: 31, login: "reviewer-a", state: "APPROVED" });
    await waitUntil(async () => (await asked("PrFacts")) > reads && (await asked("ProbeProject")) >= probes + 2, {
      timeout: 2 * PROBE_WAIT,
      message: "#31 read again, and two more probes",
    });
    expect(history("acme-demo-21").filter((line) => line.startsWith(WOULD_FIX))).toHaveLength(1);
    expect(history("acme-demo-21").filter((line) => line.startsWith("fix sent"))).toEqual([]);
    expect(store().hud.items["acme-demo-21"].worker ?? null).toBeNull();
    expect(runIsOn()).toBe(true);
  });

  it("umbrella #23's close Yes gives its would line and the Item stays", async () => {
    const [id] = await waitUntil(() => Object.entries(store().hud.questions ?? {}).find(([, question]) => question.item === "acme-demo-23" && question.question === CLOSE_23), {
      message: CLOSE_23,
    });

    await answer(id, "Yes");

    await waitForItem("acme-demo-23", (item) => Object.values(item.history ?? {}).includes(WOULD_CLOSE_23), { message: "the held close of #23" });
    expect(history("acme-demo-23")).not.toContain("closed umbrella #23");
    expect(store().hud.items["acme-demo-23"].class).not.toBe("done");
  });

  it("#37 approved and clean asks MERGE?; nothing merges before Merge now, whose merge is one would line", async function () {
    this.timeout(PROBE_WAIT + 60_000);
    // The review moves #37's `updatedAt`, so the next probe reads the clean state too.
    await fakeScenario({ control: "setMergeable", repo: "acme/demo", number: 37, value: "MERGEABLE" });
    await fakeScenario({ control: "addReview", repo: "acme/demo", number: 37, login: "reviewer-a", state: "APPROVED" });

    const [id, question] = await waitUntil(
      () => Object.entries(store().hud.questions ?? {}).find(([, question]) => question.item === "acme-demo-27" && question.question === MERGE_37),
      { timeout: PROBE_WAIT, message: MERGE_37 },
    );
    expect(id).toBe(`merge-acme-demo-27-${HEAD12_37}`);
    expect(question.options).toEqual(["Merge now", "Wait"]);
    expect(history("acme-demo-27").filter((line) => line.startsWith("would merge"))).toEqual([]);

    await answer(id, "Merge now");

    await waitForItem("acme-demo-27", (item) => Object.values(item.history ?? {}).includes(WOULD_MERGE_37), { message: "the held merge of #37" });
    expect(history("acme-demo-27").filter((line) => line.startsWith("would merge"))).toEqual([WOULD_MERGE_37]);
    expect(store().hud.items["acme-demo-27"].class).not.toBe("done");
  });

  it("no Worker started, the fake applied no mutation, and the log holds the mutations of each line the client held", async () => {
    const calls = claudeLog().filter(({ argv }) => argv.includes("--bg") || argv.includes("--resume") || argv[1] === "stop");
    expect(calls).toEqual([]);
    expect((await fakeRecorded()).mutations).toEqual([]);
    expect(engineLogLines().filter((line) => line.includes(REFUSED))).toEqual([]);
    const lines = wouldLines();
    expect(lines.filter((line) => line.includes(": would merge"))).toEqual([`acme-demo-27: ${WOULD_MERGE_37}`]);
    const wanted = lines.flatMap(mutationsOf).toSorted();
    expect(wanted).toEqual(["AddComment", "CloseIssue", "MergePullRequest", "MoveStatus", "RequestReviews", "ResolveReviewThread"]);
    // The shell relays the engine's stderr to its log a moment after the commit.
    await waitUntil(() => heldOperations().length >= wanted.length, { message: `the ${wanted.length} held mutations in the engine's log` });
    expect(heldOperations().toSorted()).toEqual(wanted);
  });
});
