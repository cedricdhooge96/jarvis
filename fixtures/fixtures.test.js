import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { test } from "node:test";
import { STATES } from "./build.mjs";

const NAMES = ["working", "stopped", "paused", "working-quiet", "empty", "agent-none", "agent-hot", "agent-reset", "starting", "parity", "reviews"];
const NOW = "2026-10-30T10:00:00.000Z";
const GATE_WORDS = ["ok", "conflict", "run", "red", "na", "wait", "stale", "changes", "differs"];

function load(name) {
    return JSON.parse(readFileSync(new URL(`./${name}.json`, import.meta.url), "utf8"));
}

for (const name of NAMES) {
    test(`${name}: keys and pinned clock`, () => {
        const state = load(name);
        // The parity state also carries the step strips of the snapshot (`strips`, board 5.14) and the report facts the
        // fake engine cannot derive from its Items (`reports`, board 6.3, P3 Task 6); it and the starting state name the
        // starts in flight (`startsInFlight`, Ruling R14), which the engine knows and the Items do not say; the parity state
        // also says which Workers' sessions run a turn (`sessions`, issue #102), the agents poll's live fact.
        // The parity state also carries what the sweep found on each machine (`resources`, board 3.13, bounded resources).
        const keys = { parity: ["hud", "inbox", "now", "reports", "resources", "sessions", "startsInFlight", "strips"], reviews: ["hud", "inbox", "now", "reports", "resources", "sessions", "startsInFlight", "strips"], starting: ["hud", "inbox", "now", "startsInFlight"] };
        assert.deepEqual(Object.keys(state).sort(), keys[name] ?? ["hud", "inbox", "now"]);
        assert.equal(state.now, NOW);
    });
}

test("every state has passed the first launch (user-flow P5, D1): it opens on the HUD", () => {
    for (const name of ["working", "stopped", "paused", "working-quiet", "empty", "agent-none", "agent-hot", "agent-reset", "starting", "parity", "reviews"]) {
        assert.equal(typeof load(name).hud.workspace.setupPassed, "string", name);
    }
});

test("working: acme-demo-103 keeps boolean gates, every other PR has four gate words", () => {
    const { items } = load("working").hud;
    assert.deepEqual(items["acme-demo-103"].pr.gates, [true, true, true, true]);
    const withPr = Object.entries(items).filter(([id, item]) => id !== "acme-demo-103" && item.pr);
    assert.ok(withPr.length > 0);
    for (const [id, item] of withPr) {
        assert.equal(item.pr.gates.length, 4, id);
        for (const word of item.pr.gates) {
            assert.ok(GATE_WORDS.includes(word), `${id}: ${word}`);
        }
    }
});

test("working: inbox entries are {id, ...doc} with a <ms>-<kind>-<tag> id", () => {
    const { inbox } = load("working");
    assert.ok(inbox.length > 0);
    for (const entry of inbox) {
        assert.match(entry.id, /^\d+-[a-z]+-[a-z0-9-]+$/);
        assert.equal(entry.id.split("-")[1], entry.kind);
    }
    assert.equal(new Set(inbox.map((entry) => entry.id)).size, inbox.length);
});

test("working-quiet: the working state with no Question, an agent at work", () => {
    const state = load("working-quiet");
    assert.deepEqual(state.hud.questions, {});
    assert.deepEqual(state.hud.items, load("working").hud.items);
    assert.ok(Object.values(state.hud.items).some((item) => item.worker?.state === "working"));
});

test("empty: no batch, no items, no questions, no inbox, set up a day before", () => {
    const state = load("empty");
    assert.deepEqual(state.hud.workspace, { batches: {}, looseBeganAt: null, paused: null, setupPassed: "2026-10-29T10:00:00.000Z" });
    assert.deepEqual(state.hud.items, {});
    assert.deepEqual(state.hud.questions, {});
    assert.deepEqual(state.inbox, []);
});

test("paused: the working state with the workspace paused, its open cards kept", () => {
    const working = load("working");
    const state = load("paused");
    assert.equal(state.hud.workspace.paused.at, "2026-10-30T09:55:00.000Z");
    assert.deepEqual({ ...state.hud.workspace, paused: null }, working.hud.workspace);
    assert.deepEqual(state.hud.items, working.hud.items);
    assert.deepEqual(state.hud.questions, working.hud.questions);
});

test("stopped and the agent states differ from working only in the workspace (stopped: R16's loose Items too)", () => {
    const working = load("working");
    assert.equal(load("stopped").hud.workspace.batches.run.state, "closed");
    const sample = JSON.parse(readFileSync(new URL("./samples/usage.json", import.meta.url), "utf8"));
    assert.deepEqual(working.hud.workspace.usage, sample);
    assert.deepEqual(load("stopped").hud.workspace.usage, sample);
    assert.equal(load("agent-none").hud.workspace.usage, undefined);
    assert.equal(load("agent-hot").hud.workspace.usage.fiveHour.usedPercentage, 92);
    assert.ok(Date.parse(load("agent-reset").hud.workspace.usage.fiveHour.resetsAt) < Date.parse(NOW));
    for (const name of ["agent-none", "agent-hot", "agent-reset"]) {
        assert.deepEqual(load(name).hud.items, working.hud.items, name);
    }
    // Ruling R16 (P3 Task 6 fix I3): the closed batch keeps its ended Items; every other Item left it, loose.
    const stopped = load("stopped").hud.items;
    assert.deepEqual(Object.keys(stopped), Object.keys(working.hud.items));
    const kept = Object.keys(stopped).filter((id) => stopped[id].batch === "run");
    assert.deepEqual(kept, ["acme-demo-103", "acme-demo-108", "acme-demo-109", "acme-demo-112"]);
    for (const [id, item] of Object.entries(stopped)) {
        const { batch: _batch, ...rest } = working.hud.items[id];
        assert.deepEqual(item, kept.includes(id) ? working.hud.items[id] : rest, id);
    }
});

test("starting: the working state with one Worker whose start is in flight (its machine named), every started one with its host", () => {
    const working = load("working").hud.items;
    const { items } = load("starting").hud;
    assert.deepEqual(items["acme-demo-102"].worker, { state: "working", port: 3102, host: "This machine" });
    assert.deepEqual(load("starting").startsInFlight, ["acme-demo-102"]);
    assert.deepEqual({ ...items, "acme-demo-102": working["acme-demo-102"] }, working);
    for (const [id, item] of Object.entries(working)) {
        if (item.worker?.state === "working") {
            assert.ok(item.worker.host, `${id}: a Worker that started has its host`);
        }
    }
});

// Board 0.1's states, one Item each, in the board's order (user-flow MVP plan, Task 13), and after the MERGE?
// rows #207 and #208: the merge card's open and failed QA (Ruling 2-R22).
const PARITY_ITEMS = [
    "acme-demo-110", "acme-demo-104", "acme-demo-15", "acme-demo-16", "acme-demo-17", "acme-demo-18", "acme-demo-102", "acme-demo-122", "acme-demo-105", "acme-demo-206",
    "acme-api-31", "acme-api-32", "acme-demo-207", "acme-demo-208", "acme-demo-111", "acme-demo-112", "acme-demo-125", "acme-demo-12", "acme-demo-21",
    "acme-demo-114", "acme-demo-115", "acme-demo-116", "acme-demo-118", "acme-demo-13", "acme-demo-119", "acme-demo-120", "acme-demo-121", "acme-demo-127",
    "acme-demo-109", "acme-demo-108", "acme-demo-33", "acme-demo-34", "acme-api-35", "acme-api-36", "acme-demo-39",
    // Issue #30: a blocked Item that waits (for a place, on another person's work) is HELD, not BLOCKED.
    "acme-demo-128", "acme-demo-129",
    "acme-demo-98", "acme-demo-99",
    // P2 Task 15: WORKING · REVIEW, and the ceiling and window cards' Items (board 5.13).
    "acme-demo-123", "acme-demo-37", "acme-demo-38",
];

test("the parity state holds one Item per state of board 0.1", () => {
    const { workspace, items, questions } = load("parity").hud;
    assert.equal(workspace.batches.run.state, "open");
    assert.deepEqual(Object.keys(items), PARITY_ITEMS);
    const ask = (id) => questions[id];
    // START?: the gate lists #110.
    assert.deepEqual(ask("run-1").items, ["acme-demo-110"]);
    assert.equal(ask("acme-demo-104-1").kind, "choice");
    assert.equal(ask("acme-demo-15-1").kind, "permission");
    // The permission cards (board 5.10): a Bash call with a rule and the Always text, a glob write with neither, an Edit.
    assert.deepEqual([ask("acme-demo-15-1").rule, ask("acme-demo-15-1").always], ["Bash(pnpm exec playwright test e2e/login.spec.ts --project=chromium)", "pnpm exec playwright test e2e/login.spec.ts --project=chromium"]);
    assert.deepEqual([ask("acme-demo-16-1").rule, ask("acme-demo-16-1").always], [null, null]);
    assert.deepEqual([ask("acme-demo-17-1").tool, ask("acme-demo-17-1").always], ["Edit", null]);
    // The Edit's command is its bare target, an absolute path (Ruling R11); #18's call Jarvis cannot read has none (R32).
    assert.ok(ask("acme-demo-17-1").command.startsWith("/"));
    assert.deepEqual([ask("acme-demo-18-1").tool, ask("acme-demo-18-1").command, ask("acme-demo-18-1").rule, ask("acme-demo-18-1").always], ["", "", null, null]);
    // The plan cards (board 5.2): #102's with a reviewer doubt and one decide point, #122's with no review and two.
    assert.equal(ask("acme-demo-102-plan-1").kind, "plan");
    assert.equal(ask("acme-demo-102-plan-1").card.review.kind, "doubt");
    assert.equal(ask("acme-demo-102-plan-1").card.decide.length, 1);
    assert.equal(ask("acme-demo-122-plan-1").card.review.kind, "noReview");
    assert.equal(ask("acme-demo-122-plan-1").card.decide.length, 2);
    assert.equal(ask("acme-demo-105-1").tests.length, 2);
    // MERGE?: board 6.1's card, its no-reviewer variant, and one with no check and no QA plan.
    const merge = ask("merge-acme-demo-206-a1b2c3d4e5f6").merge;
    assert.deepEqual([merge.pr, merge.checks, merge.approvedBy, merge.files, merge.additions, merge.deletions, merge.method, merge.qa], [120, 12, ["reviewer-a"], 5, 182, 12, "squash", { state: "passed", round: 2 }]);
    assert.deepEqual(ask("merge-acme-api-31-b2c3d4e5f6a1").merge.qa, { state: "passed", round: 1 });
    assert.equal(ask("merge-acme-api-31-b2c3d4e5f6a1").merge.onlyCheck, true);
    const bare = ask("merge-acme-api-32-c3d4e5f6a1b2").merge;
    assert.equal(bare.checks, 0);
    assert.equal(bare.onlyCheck, true);
    assert.equal("qa" in bare, false);
    assert.deepEqual(ask("merge-acme-demo-207-d4e5f6a1b2c3").merge.qa, { state: "open", round: 1 });
    assert.deepEqual(ask("merge-acme-demo-208-e5f6a1b2c3d4").merge.qa, { state: "failed", round: 2 });
    // Each card's evidence in the engine's words (`pr_merge::confirm_evidence`).
    assert.equal(ask("merge-acme-demo-206-a1b2c3d4e5f6").evidence, "All checks pass on a1b2c3d4e5f6. Method: squash.");
    assert.equal(ask("merge-acme-api-31-b2c3d4e5f6a1").evidence, "All checks pass on b2c3d4e5f6a1. Method: squash. You are the only check.");
    assert.equal(ask("merge-acme-api-32-c3d4e5f6a1b2").evidence, "No conflict on c3d4e5f6a1b2. Method: squash. You are the only check. No checks ran.");
    // Board 5.13: the ceiling card (a choice) and the window card (a confirm, as the engine asks it) with its `window`.
    assert.deepEqual([ask("ceiling-acme-demo-37-1").kind, ask("ceiling-acme-demo-37-1").options], ["choice", ["Leave it blocked", "Try once on fable"]]);
    assert.deepEqual([ask("usage-acme-demo-38-1").kind, ask("usage-acme-demo-38-1").window], ["confirm", { span: "7 days", percent: 85 }]);
    assert.equal(ask("usage-acme-demo-38-1").evidence, "resets Wed 07:36");
    // #123 is at the Review step with its Worker blocked (the engine keeps it so while Jarvis acts, Ruling R20).
    assert.deepEqual([load("parity").hud.items["acme-demo-123"].step, load("parity").hud.items["acme-demo-123"].worker.state], ["review", "blocked"]);
    // The clean-up card of board 6.2.
    assert.deepEqual(ask("clean-up-acme-demo-108").cleanUp.files.map(({ path, change }) => [path, change]), [["orders/List.tsx", "changed"], ["scratch/notes.md", "new"]]);
    // The Workers and the lines each state reads.
    assert.equal(items["acme-demo-112"].worker.host, "Build box");
    // D7: #112's agent ran; #125's start was sent to `Build box` and its row has not shown (`startsInFlight`, below),
    // and its `next` is the engine's line.
    assert.equal(items["acme-demo-125"].worker.host, "Build box");
    assert.ok(items["acme-demo-125"].next.startsWith("Build box went down before the agent started."));
    // Board 5.1's batches (D4): iteration 12 (`run`), epic #40, a done list (D9), and three loose Items.
    assert.deepEqual(Object.values(workspace.batches).map(({ id, name, mark, state }) => [id, name, mark, state]), [
        ["run", "iteration 12", "I12", "open"],
        ["b2", "epic #40", "E40", "open"],
        ["b3", "fixes list", "LIST", "done"],
    ]);
    assert.deepEqual(Object.keys(items).filter((id) => items[id].batch === undefined), ["acme-demo-125", "acme-demo-13", "acme-demo-109"]);
    assert.equal(items["acme-demo-21"].worker.role, "plan");
    // STARTING and MACHINE DOWN · STARTING (D7, Ruling R14): the engine names the machine when it sends the start, and
    // the snapshot says which starts are in flight.
    assert.equal(items["acme-demo-13"].worker.host, "This machine");
    assert.deepEqual(load("parity").startsInFlight, ["acme-demo-13", "acme-demo-125"]);
    assert.equal(items["acme-demo-112"].worker.id, undefined);
    assert.equal(items["acme-demo-127"].class, "cherry-pick");
    assert.equal(items["acme-demo-33"].next, "waits for a free agent place on This machine");
    assert.ok(items["acme-demo-34"].next.startsWith("waits for the usage window (resets "));
    // HELD · SETUP and the setup card (user-flow P1 Task 12): acme/api is proposed, its card found no tests.
    assert.equal(items["acme-api-35"].next, "waits for the repository's setup");
    assert.equal(items["acme-api-36"].next, "waits for the repository's setup");
    assert.equal(load("parity").hud.repos["acme/api"].state, "proposed");
    // WORKING · CHECKS, WORKING · FIXING and board 6.4's fix rounds (user-flow P1 Task 13); a checks round names its check (R37).
    assert.deepEqual([items["acme-demo-114"].step, items["acme-demo-114"].worker.state], ["checks", "blocked"]);
    assert.ok(items["acme-demo-114"].next.startsWith("runs the checks at "));
    // WORKING · PUBLISH (Ruling R47): Jarvis pushes the branch, its Worker blocked.
    assert.deepEqual([items["acme-demo-115"].step, items["acme-demo-115"].worker.state, items["acme-demo-115"].next], ["publish", "blocked", "pushes the branch"]);
    assert.deepEqual([items["acme-demo-116"].step, items["acme-demo-116"].pr], ["fixRound", null]);
    assert.deepEqual(items["acme-demo-118"].pr.rounds.map(({ n, cause, by, head }) => [n, cause, by, head]), [[1, "review", "reviewer-a", "a1b2c3d4e5f6"], [2, "checks", "e2e", "d4e5f6a1b2c3"]]);
    const setup = ask("setup-acme--api");
    assert.deepEqual([setup.kind, setup.item, setup.repo, setup.options, setup.setup.noTests], ["choice", null, "acme/api", ["Looks right", "Edit"], true]);
    assert.deepEqual(setup.setup.rows.map(({ name, source }) => `${name} ${source}`).slice(0, 4), ["install found", "checks empty", "parts empty", "devServer proposed"]);
    assert.deepEqual(Object.values(items["acme-demo-98"].history).slice(-4), ["merged", "moved to Done", "closed #98", "cleaned up gh-98"]);
    // Nothing asked after the fixture's clock.
    for (const [id, question] of Object.entries(questions)) {
        assert.ok(question.askedAt < NOW, id);
    }
});

test("merge-cases.json holds the named cases, each {name, target, patch, expected}", () => {
    const cases = JSON.parse(readFileSync(new URL("./merge-cases.json", import.meta.url), "utf8"));
    const names = cases.map((entry) => entry.name);
    for (const required of ["object-merge", "array-replace", "delete-key", "new-nested-key", "set-null"]) {
        assert.ok(names.includes(required), required);
    }
    for (const entry of cases) {
        assert.deepEqual(Object.keys(entry).sort(), ["expected", "name", "patch", "target"]);
    }
});

// A staleness guard: a sample or builder change without `node fixtures/build.mjs` fails here.
for (const [name, state] of Object.entries(STATES)) {
    test(`${name}.json is what build.mjs writes`, () => {
        const written = readFileSync(new URL(`./${name}.json`, import.meta.url), "utf8");
        assert.equal(written, `${JSON.stringify(state, null, 2)}\n`);
    });
}

test("build.mjs builds every fixture the tests name", () => {
    assert.deepEqual(Object.keys(STATES).sort(), [...NAMES].sort());
});

test("parity: each step strip is the sixteen steps in order, on an Item that exists, one mark current", () => {
    const { hud, strips } = load("parity");
    const order = ["issue", "rate", "start", "claim", "design", "plan", "workspace", "implement", "checks", "review", "qa", "publish", "follow", "merge", "afterMerge", "cleanUp"];
    const word = ["done", "current", "yours", "skipped", "next", "asks", "failed"];
    assert.ok(Object.keys(strips).length >= 4);
    for (const [id, strip] of Object.entries(strips)) {
        assert.ok(hud.items[id], id);
        assert.deepEqual(strip.marks.map(({ key }) => key), order, id);
        for (const { mark } of strip.marks) {
            assert.ok(word.includes(mark), `${id}: ${mark}`);
        }
        assert.equal(strip.marks.filter(({ key, mark }) => key === strip.current.step && ["current", "yours", "failed"].includes(mark)).length, 1, id);
    }
});

// User-flow P3 Task 1: the Run's caps, wakes and `start` doc are gone from every sample and state.
test("the caps are gone from the wire", () => {
    const gone = ["maxRatings", "maxStarts", "maxWorkers", "ratingsUsed", "startsUsed", "lastWake", "nextWake"];
    const samples = readdirSync(new URL("./samples/", import.meta.url)).filter((name) => name.endsWith(".json"));
    const texts = [
        ...samples.map((name) => [name, readFileSync(new URL(`./samples/${name}`, import.meta.url), "utf8")]),
        ...NAMES.map((name) => [name, readFileSync(new URL(`./${name}.json`, import.meta.url), "utf8")]),
    ];
    for (const [name, text] of texts) {
        for (const key of gone) {
            assert.ok(!text.includes(`"${key}"`), `${name}: ${key}`);
        }
        assert.ok(!text.includes('"kind": "start"') || name === "question-start.json", `${name}: a start doc`);
        assert.ok(!/"hud": \{\s*"run"/.test(text), `${name}: a Run`);
    }
    for (const name of ["inbox-new-batch.json", "inbox-add-work.json", "inbox-batch-settings.json", "inbox-issue-draft.json", "question-start.json", "question-draft.json", "batch.json", "workspace.json", "usage.json"]) {
        assert.ok(samples.includes(name), name);
    }
});

// User-flow P4 Task 6 (Task 17's review I1): the golden Quick task strip the engine's step_strip
// test pins (board 5.8) is the sixteen steps in order, one current, board 5.8's rows struck.
test("the golden Quick task strip is board 5.8's", () => {
    const golden = JSON.parse(readFileSync(new URL("./strip-quick-task.json", import.meta.url), "utf8"));
    const order = ["issue", "rate", "start", "claim", "design", "plan", "workspace", "implement", "checks", "review", "qa", "publish", "follow", "merge", "afterMerge", "cleanUp"];
    assert.deepEqual(golden.marks.map(({ key }) => key), order);
    assert.deepEqual(golden.marks.filter(({ mark }) => mark === "skipped").map(({ number }) => number), ["1", "4", "4b", "5", "10", "14"]);
    assert.deepEqual(golden.marks.filter(({ mark }) => mark === "current").map(({ key }) => key), ["implement"]);
});

test("reviews: the Reviews batch with three open Review cards of board R.5, a review item each", () => {
    const { hud } = load("reviews");
    assert.equal(hud.workspace.batches.b7.source.type, "reviews");
    const cards = Object.entries(hud.questions).filter(([, question]) => question.kind === "review");
    assert.equal(cards.length, 3);
    for (const [id, question] of cards) {
        assert.equal(hud.items[question.item].batch, "b7", id);
        assert.ok(id.startsWith(`review-${question.item}-`), id);
    }
});
