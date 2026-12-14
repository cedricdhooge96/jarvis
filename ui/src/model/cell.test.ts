import { describe, expect, test } from "vitest";
import type { Item } from "../protocol/generated/Item";
import type { ItemId } from "../protocol/generated/ItemId";
import type { FixRound } from "../protocol/generated/FixRound";
import type { Pr } from "../protocol/generated/Pr";
import linesJson from "../../../fixtures/hud-lines.json" with { type: "json" };
import { prMoveOf } from "./prMove";
import { jarvisActText, jarvisActs } from "./step";
import {
  cellGroup,
  arrivesWith,
  cellFacts,
  cellState,
  flippedCells,
  isHostDown,
  phoneSub,
  phoneWord,
  wordLines,
  type CellFacts,
  type CellGroup,
  type CellState,
  type CellWord,
} from "./cell";

const item: Pick<Item, "class" | "worker" | "pr" | "next"> = { class: "todo", worker: null, pr: null, next: "" };

const NO_FACTS: CellFacts = { asks: [], hostDown: false, held: null, paused: false, startInFlight: false, ratingInFlight: false, sessionIdle: false, relaying: false };

const facts = (more: Partial<CellFacts>): CellFacts => ({ ...NO_FACTS, ...more });

const state = (word: CellWord, sub: CellState["sub"] = null, badge: CellState["badge"] = null): CellState => ({ word, sub, badge });

const pr = (gates: Pr["gates"], owner?: "jarvis" | "reviewer" | "ci" | "you"): Pr => ({
  number: 120,
  review: null,
  gates,
  ...(owner ? { wait: { owner, who: null, text: "" } } : {}),
});

// A running Worker: its start landed, so the engine knows its job id (`id`, on the wire though the bindings skip it).
const ON_HOST = { state: "working", port: 3112, host: "This machine" } as const;

// D3 and R21 (P2 Task 15, page "P2 look decisions" L3 B): a phone cell shows its sub-word too; a long one, its short form.
describe("phoneSub", () => {
  test("a_long_sub_word_shows_its_short_form_on_a_phone", () => {
    expect(phoneSub("NO FREE MACHINE")).toBe("NO MACHINE");
    // P5-R39: a failed clone's word, as long as TWO ACCOUNTS.
    expect(phoneSub("CLONE FAILED")).toBe("NO CLONE");
  });

  test("a one-word sub-word stays whole", () => {
    expect(phoneSub("CHECKS")).toBe("CHECKS");
    expect(phoneSub("REVIEW")).toBe("REVIEW");
    expect(phoneSub("?")).toBe("?");
  });
});

// Issue #128: a PR's cell says GitHub's state: what holds it, or that it is ready.
describe("cellState: a PR's state from GitHub", () => {
  const inReview = (gates: Pr["gates"], wait: Pr["wait"], review: string | null = null): Pick<Item, "class" | "worker" | "pr" | "next"> => ({
    ...item,
    class: "in-review",
    worker: { state: "done", port: null, host: "This machine" },
    pr: { number: 120, review, gates, ...(wait ? { wait } : {}) },
  });

  test("an approved PR with its checks passed is the user's merge: APPROVED · READY TO MERGE, gold", () => {
    const approved = inReview(["ok", "ok", "ok", "na"], { owner: "you", who: null, text: "You decide the merge" }, "APPROVED");
    expect(cellState(approved, NO_FACTS)).toEqual(state("APPROVED", "READY TO MERGE"));
    expect(cellGroup("APPROVED")).toBe("needs-you");
  });

  test("a conflict is CONFLICT, whatever CI says", () => {
    const conflict = inReview(["conflict", "ok", "ok", "na"], { owner: "jarvis", who: null, text: "Jarvis fixes the conflict" }, "APPROVED");
    expect(cellState(conflict, NO_FACTS)).toEqual(state("CONFLICT"));
  });

  test("requested changes are CHANGES REQUESTED", () => {
    const changes = inReview(["ok", "ok", "changes", "na"], { owner: "jarvis", who: null, text: "Jarvis fixes the requested changes" }, "CHANGES_REQUESTED");
    expect(cellState(changes, NO_FACTS)).toEqual(state("CHANGES REQUESTED"));
  });

  test("a named reviewer's move is WAITING FOR · @<login>", () => {
    const waiting = inReview(["ok", "ok", "wait", "na"], { owner: "reviewer", who: "reviewer-a", text: "reviewer-a approves the head" }, "REVIEW_REQUIRED");
    expect(cellState(waiting, NO_FACTS)).toEqual(state("WAITING FOR", "@reviewer-a"));
  });

  test("the long words take their short forms on a phone", () => {
    expect(phoneWord("CHANGES REQUESTED")).toBe("CHANGES");
    expect(phoneWord("WAITING FOR")).toBe("WAITS");
    expect(phoneSub("READY TO MERGE")).toBe("READY");
  });
});

// Issue #128: a BLOCKED cell's PR line says why, never a gate's wait.
describe("prMoveOf: a stuck Worker on a PR", () => {
  test("a failed Worker with no line of the engine names the failure: Jarvis's move, stuck", () => {
    const failed = { ...item, class: "in-review" as const, worker: { state: "failed" as const, port: null, host: "This machine" }, pr: pr(["ok", "ok", "wait", "na"], "reviewer") };
    expect(cellState(failed, NO_FACTS)).toEqual(state("BLOCKED"));
    const move = prMoveOf(failed);
    expect([move.owner, move.text, move.tone]).toEqual(["jarvis", "the worker failed", "danger"]);
  });
});

describe("cellState: one case per state of board 0.1", () => {
  test.each<[string, Pick<Item, "class" | "worker" | "pr">, CellFacts, CellState]>([
    ["START?: an open gate lists the Item", item, facts({ asks: ["start"] }), state("START?")],
    ["QUESTION: any other open Question", item, facts({ asks: ["question"] }), state("QUESTION")],
    ["PERMISSION: an open permission prompt", item, facts({ asks: ["permission"] }), state("PERMISSION")],
    ["PLAN: an open doubt card", item, facts({ asks: ["plan"] }), state("PLAN")],
    ["QA: an open QA plan with tests", item, facts({ asks: ["qa"] }), state("QA")],
    ["MERGE?: an open merge choice", { ...item, class: "in-review", pr: pr(["ok", "ok", "ok", "ok"]) }, facts({ asks: ["merge"] }), state("MERGE?")],
    ["MACHINE DOWN: a working Worker on a host that is down", { ...item, worker: { ...ON_HOST, host: "Build box" } }, facts({ hostDown: true }), state("MACHINE DOWN")],
    ["BLOCKED: a blocked Worker", { ...item, worker: { ...ON_HOST, state: "blocked" } }, NO_FACTS, state("BLOCKED")],
    ["BLOCKED: the class blocked", { ...item, class: "blocked" }, NO_FACTS, state("BLOCKED")],
    // Issue #30: a blocked Item that only waits for room goes on by itself: HELD with the reason, not BLOCKED.
    ["HELD · NO FREE MACHINE: a failed Worker's fix round waits for a place", { ...item, class: "blocked", worker: { ...ON_HOST, state: "failed" } }, facts({ held: "NO FREE MACHINE" }), state("HELD", "NO FREE MACHINE")],
    ["HELD · USAGE: a blocked Item the usage window holds", { ...item, class: "blocked" }, facts({ held: "USAGE" }), state("HELD", "USAGE")],
    ["HELD · OTHER PERSON: its open work is another person's", { ...item, class: "blocked" }, facts({ held: "OTHER PERSON" }), state("HELD", "OTHER PERSON")],
    ["STARTING: the engine says its start is in flight", { ...item, worker: { state: "working", port: null, host: "This machine" } }, facts({ startInFlight: true }), state("STARTING")],
    ["WORKING: the Item's own Worker, no PR, is BUILDING", { ...item, worker: ON_HOST }, NO_FACTS, state("WORKING", "BUILDING")],
    ["PR · CI: a check runs", { ...item, class: "in-review", pr: pr(["ok", "run", "wait", "na"], "ci") }, NO_FACTS, state("PR · CI")],
    ["WAITING FOR · REVIEWER: the move is a reviewer's, none named", { ...item, class: "in-review", pr: pr(["ok", "ok", "wait", "ok"], "reviewer") }, NO_FACTS, state("WAITING FOR", "REVIEWER")],
    ["ON OTHERS · CI: the move is CI's, no check runs", { ...item, class: "in-review", pr: pr(["ok", "wait", "ok", "na"], "ci") }, NO_FACTS, state("ON OTHERS", "CI")],
    ["HELD · NO FREE MACHINE", item, facts({ held: "NO FREE MACHINE" }), state("HELD", "NO FREE MACHINE")],
    ["HELD · USAGE", item, facts({ held: "USAGE" }), state("HELD", "USAGE")],
    ["HELD · CLONING", item, facts({ held: "CLONING" }), state("HELD", "CLONING")],
    // Bounded resources (board 0.1, approved 4 Dec): a start held for its machine's room; and a running Item's checks
    // that wait for free disk run nothing: HELD with the reason, never WORKING.
    ["HELD · DISK FULL", item, facts({ held: "DISK FULL" }), state("HELD", "DISK FULL")],
    ["HELD · LOW MEMORY", item, facts({ held: "LOW MEMORY" }), state("HELD", "LOW MEMORY")],
    [
      "HELD · DISK FULL: a running Item's checks wait for free disk",
      { ...item, worker: { ...ON_HOST, state: "blocked" }, step: "checks", next: `${linesJson.runsTheChecks}9f8e7d6c5b4a` } as Pick<Item, "class" | "worker" | "pr">,
      facts({ held: "DISK FULL" }),
      state("HELD", "DISK FULL"),
    ],
    ["TODO", item, NO_FACTS, state("TODO")],
    ["MERGED", { ...item, class: "done", pr: pr(["ok", "ok", "ok", "ok"]) }, NO_FACTS, state("MERGED")],
    ["SKIPPED", { ...item, class: "skipped" }, NO_FACTS, state("SKIPPED")],
    ["CHAINED keeps its word", { ...item, class: "chained" }, NO_FACTS, state("CHAINED")],
    ["UMBRELLA keeps its word", { ...item, class: "umbrella" }, NO_FACTS, state("UMBRELLA")],
    ["RESUME keeps its word", { ...item, class: "resume" }, NO_FACTS, state("RESUME")],
  ])("%s", (_case, shown, given, expected) => {
    expect(cellState(shown, given)).toEqual(expected);
  });

  test("an ask wins over a blocked Worker", () => {
    // The engine holds the Worker `blocked` while its QA plan waits: the ask still names the cell.
    const blocked = { ...item, worker: { ...ON_HOST, state: "blocked" as const } };
    for (const ask of ["start", "question", "permission", "plan", "qa"] as const) {
      expect(cellState(blocked, facts({ asks: [ask] })).word, ask).not.toBe("BLOCKED");
    }
    expect(cellState({ ...item, class: "blocked" }, facts({ asks: ["question"] })).word).toBe("QUESTION");
  });

  test("a REPORT or a DESIGN card names its Item's cell, in Needs you (boards 5.6, 5.7)", () => {
    expect(cellState(item, facts({ asks: ["report"] }))).toEqual(state("REPORT"));
    expect(cellState(item, facts({ asks: ["design"] }))).toEqual(state("DESIGN"));
    expect([cellGroup("REPORT"), cellGroup("DESIGN")]).toEqual(["needs-you", "needs-you"]);
  });

  test("the most urgent ask names the cell", () => {
    expect(cellState(item, facts({ asks: ["start", "qa", "permission"] })).word).toBe("PERMISSION");
    expect(cellState(item, facts({ asks: ["merge", "question"] }))).toEqual(state("QUESTION"));
  });

  test("a working Worker on a host that is down is MACHINE DOWN, on an out-of-date host it is WORKING", () => {
    const working = { ...item, worker: { ...ON_HOST, host: "Build box" } };
    expect(cellState(working, facts({ hostDown: true })).word).toBe("MACHINE DOWN");
    // `hostDown` is R12's fact: only `unreachable` sets it, so an out-of-date host leaves it false.
    expect(cellState(working, facts({ hostDown: false }))).toEqual(state("WORKING", "BUILDING"));
  });

  // Issue #102: WORKING only while the Item's agent session runs a turn. A session the poll read idle (its turn ended or
  // was cut at the usage limit, the Worker still `working` in the store) is IDLE, in the waiting group; the start in
  // flight keeps STARTING, and Jarvis's own work keeps its word.
  test("a_live_session_that_runs_no_turn_is_idle", () => {
    const working = { ...item, worker: ON_HOST };
    expect(cellState(working, facts({ sessionIdle: true }))).toEqual(state("IDLE"));
    expect(cellGroup("IDLE")).toBe("waits");
    expect(cellState(working, facts({ sessionIdle: false }))).toEqual(state("WORKING", "BUILDING"));
    expect(cellState(working, facts({ sessionIdle: true, startInFlight: true }))).toEqual(state("STARTING"));
    const atChecks = { ...item, worker: { ...ON_HOST, state: "blocked" } as const, step: "checks" as const, next: `${linesJson.runsTheChecks}9f8e7d6c5b4a` };
    expect(cellState(atChecks, facts({ sessionIdle: true }))).toEqual(state("WORKING", "CHECKS"));
  });

  // Issue #102: the Review step the usage hold or the pause holds runs nothing (the measured WORKING · REVIEW "303 min on
  // this step"): HELD with the hold's reason, its Worker blocked, never WORKING nor BLOCKED.
  test("a_review_the_usage_hold_or_the_pause_holds_is_held", () => {
    const atReview = { ...item, worker: { ...ON_HOST, state: "blocked" } as const, step: "review" as const };
    expect(cellState({ ...atReview, next: `${linesJson.runsTheReview}a1b2c3d4e5f6` }, NO_FACTS)).toEqual(state("WORKING", "REVIEW"));
    const usage = { ...atReview, next: `${linesJson.usageAbove}95 %: reviews${linesJson.whenUsageDrops}` };
    expect(jarvisActs(usage)).toBeNull();
    expect(cellState(usage, NO_FACTS)).toEqual(state("HELD", "USAGE"));
    const paused = { ...atReview, next: `${linesJson.paused}review` };
    expect(cellState(paused, facts({ paused: true }))).toEqual(state("HELD", "PAUSED"));
  });

  // Issues #78 and #102: a Worker that reported the usage limit is `working` again with its resume held until the reset,
  // its `next` the hold's line. No agent runs: HELD · USAGE, whatever the session read says.
  test("a_worker_whose_resume_waits_for_the_reset_is_held", () => {
    const resumes = { ...item, worker: ON_HOST, next: `${linesJson.usageAbove}95 %: continues the work${linesJson.whenUsageDrops}` };
    expect(cellState(resumes, NO_FACTS)).toEqual(state("HELD", "USAGE"));
    expect(cellState(resumes, facts({ sessionIdle: true }))).toEqual(state("HELD", "USAGE"));
  });

  test("cellFacts reads the session the engine read: only `idle` is idle", () => {
    const sources = { asks: new Map(), hosts: [], parked: new Set<never>(), paused: false, relaying: new Set<never>() };
    const base = { id: "acme-demo-1" as ItemId, next: "", worker: ON_HOST, pr: null };
    expect(cellFacts({ ...base, session: "idle" }, sources).sessionIdle).toBe(true);
    expect(cellFacts({ ...base, session: "busy" }, sources).sessionIdle).toBe(false);
    expect(cellFacts(base, sources).sessionIdle).toBe(false);
  });

  // D7 (P3-D A): the engine names the machine when it sends the start (P3 Task 7); the start's row has not shown yet
  // (the engine's `startInFlight`, Ruling R14). The machine goes down: MACHINE DOWN · STARTING, red with the dashed ring.
  test("a_start_on_a_down_machine_is_machine_down_starting", () => {
    const sent = { ...item, worker: { state: "working", port: null, host: "Build box" } as const };
    expect(cellState(sent, facts({ hostDown: true, startInFlight: true }))).toEqual(state("MACHINE DOWN", "STARTING"));
    expect(cellGroup(cellState(sent, facts({ hostDown: true, startInFlight: true })).word)).toBe("problem");
    // Its row showed (no start in flight): a running agent on a lost machine, MACHINE DOWN with no sub-word.
    expect(cellState({ ...item, worker: { ...ON_HOST, host: "Build box" } }, facts({ hostDown: true }))).toEqual(state("MACHINE DOWN"));
    // While Jarvis acts on the Item (its checks), the turn ended: no start is in flight.
    const atChecks = { ...item, worker: { state: "blocked", port: 3114, host: "Build box" } as const, step: "checks" as const, next: `${linesJson.runsTheChecks}9f8e7d6c5b4a` };
    expect(cellState(atChecks, facts({ hostDown: true }))).toEqual(state("MACHINE DOWN"));
    // The machine is up: the start keeps its word.
    expect(cellState(sent, facts({ hostDown: false, startInFlight: true }))).toEqual(state("STARTING"));
  });

  // Board 4.5 (Ruling R48, parity M6): a TODO cell whose rating came back says RATED (the engine rates an Item exactly
  // while it has no Tier); HELD and PAUSED keep their own sub-word.
  test("a_rated_todo_cell_says_rated", () => {
    const rated = { ...item, tier: "c2/high" as const };
    expect(cellState(rated, NO_FACTS)).toEqual(state("TODO", "RATED"));
    expect(cellState(item, NO_FACTS)).toEqual(state("TODO"));
    expect(cellState(rated, facts({ held: "USAGE" }))).toEqual(state("HELD", "USAGE"));
    expect(cellState(rated, facts({ paused: true }))).toEqual(state("HELD", "PAUSED"));
    expect(cellState(rated, facts({ asks: ["question"] }))).toEqual(state("QUESTION"));
    expect(cellGroup("TODO")).toBe("waits");
  });

  // Board 4.5 (Ruling R48): a TODO cell whose rating the engine sent and has not answered says RATING… (the engine's
  // `itemViews[id].ratingInFlight`); with no such fact an unrated cell says TODO alone (parked, under a rate card, a
  // failed rating, or held by the pause or the usage rules).
  test("a_todo_cell_whose_rating_runs_says_rating", () => {
    expect(cellState(item, facts({ ratingInFlight: true }))).toEqual(state("TODO", "RATING…"));
    expect(cellGroup(cellState(item, facts({ ratingInFlight: true })).word)).toBe("waits");
    expect(cellState(item, facts({ ratingInFlight: false }))).toEqual(state("TODO"));
    expect(cellState({ ...item, tier: "c2/high" as const }, NO_FACTS)).toEqual(state("TODO", "RATED"));
    // HELD, PAUSED and an ask keep their own word.
    expect(cellState(item, facts({ ratingInFlight: true, held: "USAGE" }))).toEqual(state("HELD", "USAGE"));
    expect(cellState(item, facts({ ratingInFlight: true, paused: true }))).toEqual(state("HELD", "PAUSED"));
    expect(cellState(item, facts({ ratingInFlight: true, asks: ["question"] }))).toEqual(state("QUESTION"));
  });

  test("a_cell_reads_the_engines_rating_in_flight", () => {
    const todo = { id: "acme-demo-7", next: "", worker: null, step: undefined, pr: null };
    const sources = { asks: new Map(), hosts: [], parked: new Set<string>(), paused: false, relaying: new Set<string>() };
    expect(cellFacts({ ...todo, ratingInFlight: true }, sources).ratingInFlight).toBe(true);
    expect(cellFacts(todo, sources).ratingInFlight).toBe(false);
  });

  // D6 (P3-C C, board 6.6): while the workspace is paused, a waiting cell (TODO or HELD) is HELD · PAUSED, hatched.
  test("a_waiting_cell_is_held_paused_while_paused", () => {
    expect(cellState(item, facts({ paused: true }))).toEqual(state("HELD", "PAUSED"));
    expect(cellState(item, facts({ paused: true, held: "NO FREE MACHINE" }))).toEqual(state("HELD", "PAUSED"));
    expect(cellState(item, facts({ paused: true, held: "SETUP" }))).toEqual(state("HELD", "PAUSED"));
    // An agent at work finishes its step; an ask, a PR, a block and the done words keep theirs.
    expect(cellState({ ...item, worker: ON_HOST }, facts({ paused: true }))).toEqual(state("WORKING", "BUILDING"));
    expect(cellState(item, facts({ paused: true, asks: ["start"] }))).toEqual(state("START?"));
    expect(cellState({ ...item, class: "in-review", pr: pr(["ok", "run", "wait", "na"], "ci") }, facts({ paused: true }))).toEqual(state("PR · CI"));
    expect(cellState({ ...item, class: "blocked" }, facts({ paused: true }))).toEqual(state("BLOCKED"));
    expect(cellState({ ...item, class: "done", pr: pr(["ok", "ok", "ok", "ok"]) }, facts({ paused: true }))).toEqual(state("MERGED"));
    expect(cellState({ ...item, class: "chained" }, facts({ paused: true }))).toEqual(state("CHAINED"));
    // Not paused: TODO.
    expect(cellState(item, facts({ paused: false }))).toEqual(state("TODO"));
  });

  // D6 (P3 Task 5, fix round 1 I6): a start or a fix round the pause holds runs no agent: HELD · PAUSED, by the engine's
  // `paused: ` lead on the Item's `next` (`fixtures/hud-lines.json`), with no read of the Worker's job id (R14).
  test("a_held_start_is_held_paused", () => {
    const held = { ...item, worker: { state: "working", port: null } as const, next: "paused: starts after Resume" };
    expect(cellState(held, facts({ paused: true }))).toEqual(state("HELD", "PAUSED"));
    // Resumed: the start is in flight again.
    expect(cellState({ ...held, next: "" }, facts({ paused: false, startInFlight: true }))).toEqual(state("STARTING"));
  });

  test("a_held_fix_round_is_held_paused", () => {
    const fixing = { class: "in-review" as const, worker: ON_HOST, pr: pr(["ok", "red", "wait", "na"], "jarvis"), next: "paused: sends the fix round after Resume" };
    expect(cellState(fixing, facts({ paused: true }))).toEqual(state("HELD", "PAUSED"));
    // An agent the pause lets finish its step stays WORKING.
    expect(cellState({ ...fixing, next: "" }, facts({ paused: true }))).toEqual(state("WORKING", "FIXING"));
  });

  test("a_parked_item_is_not_held_by_the_pause", () => {
    const parked = { id: "acme-demo-7", next: "", worker: null, step: undefined, pr: null };
    const sources = { asks: new Map(), hosts: [], parked: new Set(["acme-demo-7"]), paused: true, relaying: new Set<string>() };
    expect(cellFacts(parked, sources).paused).toBe(false);
    expect(cellFacts({ ...parked, id: "acme-demo-8" }, sources).paused).toBe(true);
  });

  test("only the engine's fact makes a working Worker STARTING: never a missing host or job id", () => {
    expect(cellState({ ...item, worker: { state: "working", port: null } }, NO_FACTS)).toEqual(state("WORKING", "BUILDING"));
    expect(cellState({ ...item, worker: ON_HOST }, facts({ startInFlight: true }))).toEqual(state("STARTING"));
  });

  test("a blocked Worker on a host that is down is BLOCKED", () => {
    expect(cellState({ ...item, worker: { ...ON_HOST, state: "blocked" } }, facts({ hostDown: true })).word).toBe("BLOCKED");
  });

  test("a plan Agent is PLANNING, a cause (Research), design or brainstorm Agent has no sub-word", () => {
    expect(cellState({ ...item, worker: { ...ON_HOST, role: "plan" } }, NO_FACTS)).toEqual(state("WORKING", "PLANNING"));
    expect(cellState({ ...item, worker: { ...ON_HOST, role: "cause" } }, NO_FACTS)).toEqual(state("WORKING"));
    expect(cellState({ ...item, worker: { ...ON_HOST, role: "design" } }, NO_FACTS)).toEqual(state("WORKING"));
    expect(cellState({ ...item, worker: { ...ON_HOST, role: "brainstorm" } }, NO_FACTS)).toEqual(state("WORKING"));
  });

  test("a Worker with a PR is FIXING", () => {
    const fixing = { class: "in-review" as const, worker: ON_HOST, pr: pr(["ok", "red", "wait", "na"], "jarvis") };
    expect(cellState(fixing, NO_FACTS)).toEqual(state("WORKING", "FIXING"));
  });

  test("a running check is PR · CI whoever owns the move", () => {
    for (const owner of ["jarvis", "reviewer", "ci", "you"] as const) {
      expect(cellState({ ...item, class: "in-review", pr: pr(["ok", "run", "wait", "na"], owner) }, NO_FACTS), owner).toEqual(state("PR · CI"));
    }
  });

  test("Jarvis's move, yours, or no wait at all is PR · CI", () => {
    expect(cellState({ ...item, class: "in-review", pr: pr(["ok", "red", "ok", "na"], "jarvis") }, NO_FACTS).word).toBe("PR · CI");
    expect(cellState({ ...item, class: "in-review", pr: pr(["ok", "ok", "ok", "ok"]) }, NO_FACTS).word).toBe("PR · CI");
  });

  test("a cherry-pick class adds CP and keeps no word of its own", () => {
    const picking = { ...item, class: "cherry-pick" as const };
    expect(cellState({ ...picking, pr: pr(["ok", "run", "na", "na"], "ci") }, NO_FACTS)).toEqual(state("PR · CI", null, "CP"));
    expect(cellState({ ...picking, pr: pr(["ok", "ok", "wait", "na"], "reviewer") }, NO_FACTS)).toEqual(state("WAITING FOR", "REVIEWER", "CP"));
    expect(cellState({ ...picking, worker: ON_HOST, pr: pr(["ok", "red", "na", "na"], "jarvis") }, NO_FACTS)).toEqual(state("WORKING", "FIXING", "CP"));
    expect(cellState({ ...picking, worker: { state: "working", port: null } }, facts({ startInFlight: true }))).toEqual(state("STARTING", null, "CP"));
    // An ask, a blocked Worker and a host that is down are not the PR's or the Worker's state: no badge.
    expect(cellState(picking, facts({ asks: ["merge"] }))).toEqual(state("MERGE?"));
    expect(cellState({ ...picking, worker: { ...ON_HOST, state: "blocked" } }, NO_FACTS)).toEqual(state("BLOCKED"));
    expect(cellState({ ...picking, worker: ON_HOST }, facts({ hostDown: true }))).toEqual(state("MACHINE DOWN"));
  });

  test("a failed Worker is BLOCKED", () => {
    expect(cellState({ ...item, worker: { ...ON_HOST, state: "failed" } }, NO_FACTS)).toEqual(state("BLOCKED"));
  });

  // Issue #114: the merge (or the skip) stops a live Worker, which the engine marks failed; the Item ended, so its
  // cell is MERGED (or SKIPPED), never BLOCKED, whether its worktree was kept or removed.
  test("an ended Item's stopped Worker shows the Item's class", () => {
    expect(cellState({ ...item, class: "done", worker: { ...ON_HOST, state: "failed" } }, NO_FACTS)).toEqual(state("MERGED"));
    expect(cellState({ ...item, class: "skipped", worker: { ...ON_HOST, state: "failed" } }, NO_FACTS)).toEqual(state("SKIPPED"));
    expect(cellState({ ...item, class: "done", worker: { ...ON_HOST, state: "blocked" } }, NO_FACTS)).toEqual(state("MERGED"));
  });

  test("a done Worker shows its class", () => {
    expect(cellState({ ...item, class: "done", worker: { ...ON_HOST, state: "done" } }, NO_FACTS)).toEqual(state("MERGED"));
  });

  test("an unknown class or Worker state is UNKNOWN", () => {
    expect(cellState({ ...item, class: "parked" as Item["class"] }, NO_FACTS)).toEqual(state("UNKNOWN"));
    expect(cellState({ ...item, worker: { ...ON_HOST, state: "idle" as "working" } }, NO_FACTS)).toEqual(state("UNKNOWN"));
    // An ask still wins: the HUD can answer it.
    expect(cellState({ ...item, class: "parked" as Item["class"] }, facts({ asks: ["question"] })).word).toBe("QUESTION");
  });

  // R8 reads whose move it is by the HUD's one move rule (`prMoveOf`): the Item's own `next` line comes first.
  test("a draft PR is PR · CI", () => {
    const draft = { ...item, class: "in-review" as const, pr: pr(["ok", "ok", "wait", "na"], "reviewer"), next: linesJson.prIsADraft };
    expect(prMoveOf(draft).owner).toBe("you");
    expect(cellState(draft, NO_FACTS)).toEqual(state("PR · CI"));
  });

  test("any other line of the engine's with no Worker is your move: PR · CI", () => {
    const held = { ...item, class: "in-review" as const, pr: pr(["ok", "ok", "ok", "na"], "ci"), next: "fix waits for a free slot" };
    expect(cellState(held, NO_FACTS)).toEqual(state("PR · CI"));
  });

  test("the cell's owner is the panel's: a PR with no stored wait takes the move its gates give", () => {
    const waiting = { ...item, class: "in-review" as const, pr: pr(["ok", "ok", "wait", "na"]) };
    expect(prMoveOf(waiting).owner).toBe("reviewer");
    expect(cellState(waiting, NO_FACTS)).toEqual(state("WAITING FOR", "REVIEWER"));
  });

  test("a held line on an Item that is not todo holds nothing", () => {
    expect(cellState({ ...item, class: "in-review", pr: pr(["ok", "ok", "ok", "ok"]) }, facts({ held: "NO FREE MACHINE" })).word).toBe("PR · CI");
  });
});

/*
 * User-flow P1 Task 13 (board 0.1: "sub-word PLANNING, BUILDING, CHECKS, REVIEW, FIXING"). While Jarvis runs the
 * checks (step 8) the engine keeps the Worker `blocked` (its turn ended, its session kept for a fix round), at
 * `step` `checks` with the `next` line `runsTheChecks`: Jarvis acts, so the cell is WORKING, not BLOCKED.
 */
describe("the flow's steps in the cell (user-flow P1 Task 13)", () => {
  const atChecks = {
    ...item,
    worker: { ...ON_HOST, state: "blocked" },
    step: "checks",
    next: `${linesJson.runsTheChecks}a1b2c3d4e5f6`,
  } satisfies Pick<Item, "class" | "worker" | "pr" | "next" | "step">;

  test("checks_shows_working_checks", () => {
    expect(cellState(atChecks, NO_FACTS)).toEqual(state("WORKING", "CHECKS"));
    // A fix round's checks on a PR, and a cherry-pick's with its CP badge.
    const onPr = { ...atChecks, class: "in-review" as const, pr: pr(["ok", "red", "wait", "na"], "jarvis") };
    expect(cellState(onPr, NO_FACTS)).toEqual(state("WORKING", "CHECKS"));
    expect(cellState({ ...onPr, class: "cherry-pick" }, NO_FACTS)).toEqual(state("WORKING", "CHECKS", "CP"));
  });

  test("an ask still comes first while the checks run", () => {
    expect(cellState(atChecks, facts({ asks: ["question"] }))).toEqual(state("QUESTION"));
  });

  test("a checks block keeps its step and is BLOCKED: its line says why", () => {
    const stillFail = { ...atChecks, worker: { ...ON_HOST, state: "failed" as const }, next: `${linesJson.checksStillFail}npm test` };
    expect(cellState(stillFail, NO_FACTS)).toEqual(state("BLOCKED"));
    // The write guard's hold: the checks ran, their next step is not sent.
    expect(cellState({ ...atChecks, next: linesJson.checksHeld }, NO_FACTS)).toEqual(state("BLOCKED"));
  });

  test("a_fix_round_shows_working_fixing", () => {
    // A failed check's fix round comes before the PR: the Worker fixes, it does not build.
    const fixing = { ...item, worker: ON_HOST, step: "fixRound" } satisfies Pick<Item, "class" | "worker" | "pr" | "next" | "step">;
    expect(cellState(fixing, NO_FACTS)).toEqual(state("WORKING", "FIXING"));
    expect(cellState({ ...fixing, step: "implement" }, NO_FACTS)).toEqual(state("WORKING", "BUILDING"));
  });

  // P2 Task 15, Ruling R20 (board 0.1: the sub-word REVIEW). Jarvis acts while the Review step runs (`item.step`
  // `review` and the engine's "runs the review at <sha12>" line), as at the checks and the publish: the engine keeps
  // the Worker `blocked` then. A fix round keeps FIXING, whatever step it was asked at.
  test("review_shows_working_review", () => {
    const RUNS = `${linesJson.runsTheReview}a1b2c3d4e5f6`;
    const reviewing = { ...item, worker: { ...ON_HOST, state: "blocked" }, step: "review", next: RUNS } satisfies Pick<Item, "class" | "worker" | "pr" | "next" | "step">;
    expect(cellState(reviewing, NO_FACTS)).toEqual(state("WORKING", "REVIEW"));
    expect(cellState({ ...reviewing, class: "cherry-pick" }, NO_FACTS)).toEqual(state("WORKING", "REVIEW", "CP"));
    // The review's fix round: the Worker fixes.
    expect(cellState({ ...reviewing, worker: ON_HOST, step: "fixRound", next: "" }, NO_FACTS)).toEqual(state("WORKING", "FIXING"));
    // An ask still comes first; a host that is down wins over the review.
    expect(cellState(reviewing, facts({ asks: ["question"] }))).toEqual(state("QUESTION"));
    expect(cellState(reviewing, facts({ hostDown: true }))).toEqual(state("MACHINE DOWN"));
  });

  // Issue #143: the cell follows the Worker. At the review step, with no review running, a Worker that works is
  // WORKING only while its session runs a turn (the same words as at any step), IDLE while the session runs none; a
  // Worker whose turn ended and nothing runs is BLOCKED; a sent answer that waits for its relay is RELAYING.
  test("at_the_review_step_with_no_review_running_the_cell_follows_the_worker", () => {
    const atReview = { ...item, worker: ON_HOST, step: "review", next: "" } satisfies Pick<Item, "class" | "worker" | "pr" | "next" | "step">;
    expect(cellState(atReview, NO_FACTS)).toEqual(state("WORKING", "BUILDING"));
    expect(cellState(atReview, facts({ sessionIdle: true }))).toEqual(state("IDLE"));
    // A stale "runs the review" line does not make a Worker that works into a review.
    const stale = { ...atReview, next: `${linesJson.runsTheReview}a1b2c3d4e5f6` };
    expect(cellState(stale, facts({ sessionIdle: true }))).toEqual(state("IDLE"));
    const ended = { ...atReview, worker: { ...ON_HOST, state: "blocked" } } satisfies Pick<Item, "class" | "worker" | "pr" | "next" | "step">;
    expect(cellState(ended, NO_FACTS)).toEqual(state("BLOCKED"));
    expect(cellState({ ...ended, next: "waits for your answer" }, NO_FACTS)).toEqual(state("BLOCKED"));
    expect(cellState(ended, facts({ relaying: true }))).toEqual(state("WORKING", "RELAYING"));
    expect(jarvisActs(ended)).toBeNull();
    expect(jarvisActText(ended)).toBeNull();
  });

  // A review block keeps the step, and is BLOCKED: its `next` line (the plan's "review did not run: …" and "review
  // still finds: …") or a failed Worker says why, as a checks block does.
  test("a_review_block_is_blocked", () => {
    const reviewing = { ...item, worker: { ...ON_HOST, state: "blocked" }, step: "review" } satisfies Pick<Item, "class" | "worker" | "pr" | "next" | "step">;
    expect(cellState({ ...reviewing, next: "review still finds: an unchecked path in src/export.ts" }, NO_FACTS)).toEqual(state("BLOCKED"));
    expect(cellState({ ...reviewing, next: "review did not run: codex is not installed" }, NO_FACTS)).toEqual(state("BLOCKED"));
    expect(cellState({ ...reviewing, worker: { ...ON_HOST, state: "failed" } }, NO_FACTS)).toEqual(state("BLOCKED"));
  });

  // Issue #128: the fetch of the PR branch's new commits before the Worker merges them is Jarvis's fix at work.
  test("the fetch of the PR branch's new commits is WORKING · FIXING, never BLOCKED", () => {
    const fetching = { ...item, class: "in-review" as const, worker: { ...ON_HOST, state: "blocked" as const }, step: "publish" as const, next: linesJson.fetchesThePrBranch, pr: pr(["ok", "ok", "ok", "na"], "jarvis") };
    expect(cellState(fetching, NO_FACTS)).toEqual(state("WORKING", "FIXING"));
    expect(jarvisActText(fetching)).toBe("Jarvis pushes the fix");
  });

  test("Jarvis reviews: its words in the next move", () => {
    const worker = { ...ON_HOST, state: "blocked" } as const;
    const next = `${linesJson.runsTheReview}a1b2c3d4e5f6`;
    expect(jarvisActs({ step: "review", next, pr: null, worker })).toBe("REVIEW");
    expect(jarvisActText({ step: "review", next, pr: null, worker })).toBe("Jarvis reviews the commit");
    expect(jarvisActs({ step: "review", next: "review did not run: no reviewer", pr: null, worker: ON_HOST })).toBeNull();
  });

  // Ruling R22: the review block lines are the engine's, shared through fixtures/hud-lines.json.
  test("a_review_block_reads_the_engines_shared_lines", () => {
    for (const lead of [linesJson.reviewDidNotRun, linesJson.reviewStillFinds]) {
      expect(jarvisActs({ step: "review", next: `${lead}x`, pr: null, worker: ON_HOST }), lead).toBeNull();
    }
    // The review runs on the engine's own "runs the review at <sha12>" line, with the Worker's turn ended.
    expect(jarvisActs({ step: "review", next: `${linesJson.runsTheReview}a1b2c3d4e5f6`, pr: null, worker: { ...ON_HOST, state: "blocked" } })).toBe("REVIEW");
  });

  // Task 7, Ruling R20: a Review step's fix round (`RoundCause::Reviewer`, on a PR too) is the Worker's: WORKING ·
  // FIXING; then Jarvis runs the checks and the review again, each WORKING with its own word.
  test("a_reviewer_fix_round_on_a_pr_is_fixing_then_checks_then_review", () => {
    const round: FixRound = { n: 1, cause: "reviewer", by: "claude, codex", at: "2026-11-19T10:00:00Z", head: null };
    const onPr = { ...item, class: "in-review" as const, pr: { ...pr(["ok", "ok", "wait", "na"]), rounds: [round] } };
    expect(cellState({ ...onPr, worker: ON_HOST, step: "fixRound", next: "" }, NO_FACTS)).toEqual(state("WORKING", "FIXING"));
    expect(cellState({ ...onPr, worker: { ...ON_HOST, state: "blocked" }, step: "checks", next: `${linesJson.runsTheChecks}a1b2c3d4e5f6` }, NO_FACTS)).toEqual(state("WORKING", "CHECKS"));
    expect(cellState({ ...onPr, worker: { ...ON_HOST, state: "blocked" }, step: "review", next: `${linesJson.runsTheReview}a1b2c3d4e5f6` }, NO_FACTS)).toEqual(state("WORKING", "REVIEW"));
  });

  // The P1 minor: a Worker on a host that is down is MACHINE DOWN, also while Jarvis acts on it.
  test("machine_down_wins_over_checks", () => {
    expect(cellState(atChecks, facts({ hostDown: true }))).toEqual(state("MACHINE DOWN"));
    const publishing = { ...atChecks, step: "publish" as const, next: linesJson.pushesTheBranch };
    expect(cellState(publishing, facts({ hostDown: true }))).toEqual(state("MACHINE DOWN"));
    // An ask still comes first; with the host up, Jarvis acts.
    expect(cellState(atChecks, facts({ hostDown: true, asks: ["question"] }))).toEqual(state("QUESTION"));
    expect(cellState(atChecks, facts({ hostDown: false }))).toEqual(state("WORKING", "CHECKS"));
  });

  test("a Worker whose turn ended is on a host that is down only while Jarvis acts on it", () => {
    const hosts = [{ name: "Build box", state: { type: "unreachable", since: "2026-11-19T09:00:00Z", reason: "ssh failed" } }] as const;
    const blocked = { state: "blocked", host: "Build box" } as const;
    expect(isHostDown(blocked, hosts)).toBe(false);
    expect(isHostDown(blocked, hosts, { jarvisActs: true })).toBe(true);
    expect(isHostDown({ state: "working", host: "Build box" }, hosts)).toBe(true);
    expect(isHostDown(null, hosts, { jarvisActs: true })).toBe(false);
  });

  test("Jarvis's move on the PR while the checks run", () => {
    const onPr = { ...atChecks, class: "in-review" as const, pr: pr(["ok", "red", "wait", "na"], "jarvis") };
    expect(prMoveOf(onPr)).toMatchObject({ owner: "jarvis", text: "Jarvis runs the checks", subject: "Jarvis" });
  });
});

/*
 * Ruling R47 (final review I1). From the agent's end until the PR is open, and while a fix round's push and replies go
 * out, the engine keeps the Worker `blocked` at `step` `publish`. Jarvis acts there: the engine's own `next` lines
 * (`fixtures/hud-lines.json`) make the cell WORKING · PUBLISH, or WORKING · FIXING for a PR's fix round. A publish
 * block or the write guard's hold keeps the step but not those lines: BLOCKED.
 */
describe("Jarvis publishes or answers (Ruling R47)", () => {
  const publishing = {
    ...item,
    worker: { ...ON_HOST, state: "blocked" },
    step: "publish",
    next: linesJson.pushesTheBranch,
  } satisfies Pick<Item, "class" | "worker" | "pr" | "next" | "step">;
  const onPr = { ...publishing, class: "in-review" as const, pr: pr(["ok", "red", "wait", "na"], "jarvis") };

  test("the push and the open of a new PR are WORKING · PUBLISH", () => {
    expect(cellState(publishing, NO_FACTS)).toEqual(state("WORKING", "PUBLISH"));
    expect(cellState({ ...publishing, next: `${linesJson.opensAPrFor}gh-101` }, NO_FACTS)).toEqual(state("WORKING", "PUBLISH"));
    expect(cellState({ ...publishing, class: "cherry-pick" }, NO_FACTS)).toEqual(state("WORKING", "PUBLISH", "CP"));
  });

  test("a fix round's push and replies are WORKING · FIXING", () => {
    expect(cellState(onPr, NO_FACTS)).toEqual(state("WORKING", "FIXING"));
    expect(cellState({ ...onPr, next: linesJson.answersTheThreads }, NO_FACTS)).toEqual(state("WORKING", "FIXING"));
    expect(cellState({ ...onPr, next: linesJson.checksWhichRepliesLanded }, NO_FACTS)).toEqual(state("WORKING", "FIXING"));
  });

  test("a publish block and the guard's hold are BLOCKED: their line says why", () => {
    const refused = { ...publishing, worker: { ...ON_HOST, state: "failed" as const }, next: "push refused: non-fast-forward" };
    expect(cellState(refused, NO_FACTS)).toEqual(state("BLOCKED"));
    expect(cellState({ ...publishing, next: "the write guard is on: the branch is not pushed and no PR opened" }, NO_FACTS)).toEqual(
      state("BLOCKED"),
    );
    // The line alone is not enough: at another step it is no publish.
    expect(cellState({ ...publishing, step: "implement" }, NO_FACTS)).toEqual(state("BLOCKED"));
  });

  test("Jarvis's move on the PR while it pushes the fix and answers, never the user's", () => {
    expect(prMoveOf(onPr)).toMatchObject({ owner: "jarvis", text: "Jarvis pushes the fix", tone: "progress" });
    expect(prMoveOf({ ...onPr, next: linesJson.answersTheThreads })).toMatchObject({
      owner: "jarvis",
      text: "Jarvis answers the review threads",
      tone: "progress",
    });
    expect(prMoveOf({ ...onPr, next: linesJson.checksWhichRepliesLanded })).toMatchObject({
      owner: "jarvis",
      text: "Jarvis checks which replies landed",
      tone: "progress",
    });
  });
});

/*
 * Issue #83: with a fixed QA port, an Item whose checks passed waits at QA for its turn on the port while another Item
 * holds it. The engine hands it on by itself: HELD · QA PORT, never BLOCKED.
 */
describe("an Item that waits for the fixed QA port (issue #83)", () => {
  const waiting = {
    ...item,
    worker: { ...ON_HOST, state: "blocked" },
    step: "qa",
    next: `${linesJson.waitsForTheQaPort}3000 (#16 is in QA)`,
  } satisfies Pick<Item, "class" | "worker" | "pr" | "next" | "step">;

  test("is HELD · QA PORT", () => {
    expect(cellState(waiting, NO_FACTS)).toEqual(state("HELD", "QA PORT"));
    expect(cellState({ ...waiting, next: `${linesJson.waitsForTheQaPort}3000` }, NO_FACTS)).toEqual(state("HELD", "QA PORT"));
  });
});

/*
 * Issue #30 (the owner's comment of 2026-12-02): after the Worker's `QA:` line the engine keeps it `blocked` while the
 * QA author writes the tests (up to 15 minutes, again on each round after a Fail). Jarvis acts there, and the user's
 * QA card comes next: WORKING · QA PLAN, never BLOCKED. A dev server that did not start and a failed author are blocks.
 */
describe("Jarvis writes the QA plan (issue #30)", () => {
  const writing = {
    ...item,
    worker: { ...ON_HOST, state: "blocked" },
    step: "qa",
    next: linesJson.waitsForTheQaPlan,
  } satisfies Pick<Item, "class" | "worker" | "pr" | "next" | "step">;

  test("the QA author's run is WORKING · QA PLAN", () => {
    expect(cellState(writing, NO_FACTS)).toEqual(state("WORKING", "QA PLAN"));
    expect(jarvisActText(writing)).toBe("Jarvis writes the QA plan");
  });

  test("on a PR's round it is Jarvis's move too, and a cherry-pick keeps its badge", () => {
    const onPr = { ...writing, class: "in-review" as const, pr: pr(["ok", "ok", "ok", "na"], "you") };
    expect(cellState({ ...writing, class: "cherry-pick" }, NO_FACTS)).toEqual(state("WORKING", "QA PLAN", "CP"));
    expect(prMoveOf(onPr)).toMatchObject({ owner: "jarvis", text: "Jarvis writes the QA plan", tone: "progress" });
  });

  test("the open QA card is QA, over the author's line", () => {
    expect(cellState(writing, facts({ asks: ["qa"] }))).toEqual(state("QA"));
  });

  test("a dev server that did not start and a failed author are BLOCKED: their line says what ends it", () => {
    expect(cellState({ ...writing, next: "dev server did not start: port 3112 is taken; the QA plan waits for it" }, NO_FACTS)).toEqual(state("BLOCKED"));
    expect(cellState({ ...writing, next: "QA author failed: timed out" }, NO_FACTS)).toEqual(state("BLOCKED"));
  });
});

describe("phoneWord", () => {
  test.each<[CellWord, string]>([
    ["QUESTION", "ASK"],
    ["PERMISSION", "ALLOW?"],
    ["MACHINE DOWN", "DOWN"],
    ["ON OTHERS", "OTHERS"],
    ["STARTING", "STARTS"],
  ])("%s is %s on a phone", (word, short) => {
    expect(phoneWord(word)).toBe(short);
  });

  test("every other word stays", () => {
    expect(phoneWord("MERGE?")).toBe("MERGE?");
    expect(phoneWord("PR · CI")).toBe("PR · CI");
  });
});

describe("cellGroup", () => {
  test.each<[CellWord, CellGroup]>([
    ["START?", "needs-you"],
    ["QUESTION", "needs-you"],
    ["PERMISSION", "needs-you"],
    ["PLAN", "needs-you"],
    ["QA", "needs-you"],
    ["MERGE?", "needs-you"],
    ["WORKING", "working"],
    ["STARTING", "working"],
    ["PR · CI", "working"],
    ["ON OTHERS", "working"],
    ["TODO", "waits"],
    ["HELD", "waits"],
    ["CHAINED", "waits"],
    ["UMBRELLA", "waits"],
    ["RESUME", "waits"],
    ["BLOCKED", "problem"],
    ["MACHINE DOWN", "problem"],
    ["MERGED", "done"],
    ["SKIPPED", "none"],
    ["UNKNOWN", "none"],
  ])("%s is in %s", (word, group) => {
    expect(cellGroup(word)).toBe(group);
  });
});

// Board 0.1: only BLOCKED and MERGED play an arrival, once; MACHINE DOWN reads on two lines.
describe("arrivesWith and wordLines", () => {
  test.each<[CellWord, boolean]>([
    ["BLOCKED", true],
    ["MERGED", true],
    ["WORKING", false],
    ["MACHINE DOWN", false],
    ["QUESTION", false],
  ])("%s arrives: %s", (word, arrives) => {
    expect(arrivesWith(word)).toBe(arrives);
  });

  test("MACHINE DOWN takes two lines, every other word one", () => {
    expect(wordLines("MACHINE DOWN")).toEqual(["MACHINE", "DOWN"]);
    expect(wordLines("ON OTHERS")).toEqual(["ON OTHERS"]);
  });
});

describe("flippedCells", () => {
  const words = (entries: [string, CellWord][]) => new Map(entries);

  test("a cell flips when it is in both renders and its word changed", () => {
    const before = words([["a", "TODO"], ["b", "PR · CI"]]);
    const after = words([["a", "PR · CI"], ["b", "PR · CI"]]);

    expect(flippedCells(before, after)).toEqual([{ id: "a", word: "PR · CI" }]);
  });

  test("a new cell does not flip", () => {
    expect(flippedCells(words([["a", "TODO"]]), words([["a", "TODO"], ["b", "TODO"]]))).toEqual([]);
  });
});

// User-flow P4 (Ruling R3): with step 13 off, Jarvis merges nothing; the Item waits in review until the user merges or
// closes the PR on GitHub. Board 0.1's waiting colour, still: no ask, so no card and no notification.
describe("a flow with Merge or Follow switched off (Ruling R3)", () => {
  const inReview: Pick<Item, "class" | "worker" | "pr" | "next"> = { class: "in-review", worker: { state: "done", port: null }, pr: pr(["ok", "ok", "ok", "na"], "you"), next: linesJson.mergeIsOff };

  test("step_13_off_shows_waits_for_merge_in_the_waiting_colour", () => {
    const shown = cellState(inReview, NO_FACTS);
    expect(shown).toEqual(state("WAITS FOR MERGE"));
    expect(cellGroup(shown.word)).toBe("waits");
    expect(arrivesWith(shown.word)).toBe(false);
    expect(wordLines(shown.word)).toEqual(["WAITS", "FOR MERGE"]);
    expect(phoneWord(shown.word)).toBe("MERGE OFF");
    // An ask still comes first, and a fix round's Worker works.
    expect(cellState(inReview, facts({ asks: ["question"] })).word).toBe("QUESTION");
    expect(cellState({ ...inReview, worker: ON_HOST }, NO_FACTS).word).toBe("WORKING");
  });

  test("step_12_off_the_pr_line_is_the_users_move", () => {
    const wait = { owner: "you" as const, who: null, text: "You fix the failing checks: Follow CI and reviews is switched off" };
    const red: Pick<Item, "class" | "worker" | "pr" | "next"> = {
      class: "in-review",
      worker: { state: "done", port: null },
      pr: { ...pr(["ok", "red", "ok", "na"]), wait },
      next: `checks fail: build, deploy; ${linesJson.followIsOff}`,
    };
    const move = prMoveOf(red);
    expect([move.owner, move.text, move.chip, move.tone]).toEqual(["you", wait.text, "YOU", "attention"]);
  });
});

/*
 * Issue #30 (the maintainer's decision of 2026-12-03): the user sent the QA verdict, and the engine relays it to the
 * Worker at its next read. Until the Worker's next turn starts, the Worker stays `blocked` and the card is closed: Jarvis
 * acts, so the cell is WORKING · RELAYING (Jarvis's colour), never BLOCKED with its flash. Board 0.1 has no word for it.
 */
describe("Jarvis relays the QA verdict (issue #30)", () => {
  const atQa = {
    ...item,
    worker: { ...ON_HOST, state: "blocked" },
    step: "qa",
    next: linesJson.waitsForYourQa,
  } satisfies Pick<Item, "class" | "worker" | "pr" | "next" | "step">;

  test("a sent verdict that waits for its relay is WORKING · RELAYING, in Jarvis's colour, and does not flash", () => {
    expect(cellState(atQa, NO_FACTS)).toEqual(state("BLOCKED"));
    expect(cellState(atQa, facts({ relaying: true }))).toEqual(state("WORKING", "RELAYING"));
    expect(cellGroup("WORKING")).toBe("working");
    expect(cellState({ ...atQa, class: "cherry-pick" }, facts({ relaying: true }))).toEqual(state("WORKING", "RELAYING", "CP"));
  });

  test("once the Worker's next turn starts, its own word comes back", () => {
    expect(cellState({ ...atQa, worker: ON_HOST, next: "" }, facts({ relaying: true }))).toEqual(state("WORKING", "BUILDING"));
  });

  test("an open card still wins, and a machine that is down shows MACHINE DOWN: the relay waits for it", () => {
    expect(cellState(atQa, facts({ relaying: true, asks: ["question"] }))).toEqual(state("QUESTION"));
    expect(cellState(atQa, facts({ relaying: true, hostDown: true }))).toEqual(state("MACHINE DOWN"));
  });

  test("cellFacts reads the relay from its sources, and counts the blocked Worker's machine", () => {
    const down: Parameters<typeof isHostDown>[1] = [{ name: "This machine", state: { type: "unreachable", since: "2026-12-03T10:00:00Z", reason: "ssh: timed out" } }];
    const sources = { asks: new Map(), hosts: down, parked: new Set<string>(), paused: false, relaying: new Set(["acme-demo-1"]) };
    const base = { id: "acme-demo-1" as ItemId, next: linesJson.waitsForYourQa, worker: atQa.worker, step: "qa" as const, pr: null };
    expect(cellFacts(base, sources)).toMatchObject({ relaying: true, hostDown: true });
    expect(cellFacts({ ...base, id: "acme-demo-2" as ItemId }, sources)).toMatchObject({ relaying: false, hostDown: false });
  });
});

// The Review desk (board R.0): a review item's words, which its desk row shows.
describe("cellState: a review item", () => {
  const HEAD = "a".repeat(40);
  const requested = { author: "teammate-a", authorIsBot: false, createdAt: "2026-12-01T09:00:00Z", head: HEAD, base: "main", draft: false };
  const review: Pick<Item, "class" | "worker" | "pr" | "next" | "requestedReview"> = { class: "in-review", worker: null, pr: null, next: "", requestedReview: requested };
  const view = (more: Partial<NonNullable<CellFacts["review"]>> = {}): CellFacts["review"] => ({ reading: false, ...more });

  test("a reading review item reads TODO · READING", () => {
    expect(cellState(review, facts({ review: view({ reading: true }) }))).toEqual(state("TODO", "READING"));
  });

  test("a review item with a card reads REVIEW?", () => {
    expect(cellState(review, facts({ asks: ["review"], review: view() }))).toEqual(state("REVIEW?"));
    expect(cellGroup("REVIEW?")).toBe("needs-you");
  });

  test("a deep review reads WORKING · DEEP REVIEW", () => {
    const deep = { ...review, requestedReview: { ...requested, deep: { head: HEAD, state: "running" as const, worktree: "gh-324-deep" } } };
    expect(cellState(deep, facts({ review: view() }))).toEqual(state("WORKING", "DEEP REVIEW"));
  });

  test("after a change request it reads WAITING FOR · @login", () => {
    expect(cellState(review, facts({ review: view({ waitsFor: "teammate-a" }) }))).toEqual(state("WAITING FOR", "@teammate-a"));
  });

  test("after an approval it reads the followed PR's words (WAITING FOR · CI, MERGE?, MERGED)", () => {
    const approved = { ...review, requestedReview: { ...requested, approvedHead: HEAD }, pr: pr(["ok", "run", "ok", "na"], "ci") };
    // The checks run: CI's own wait, whoever the engine names.
    expect(cellState({ ...approved, pr: pr(["ok", "run", "ok", "na"]) }, facts({ review: view() }))).toEqual(state("WAITING FOR", "CI"));
    // Jarvis runs nothing on a review item's CI: its checks that run are CI's wait too, never PR · CI.
    expect(cellState(approved, facts({ review: view() }))).toEqual(state("WAITING FOR", "CI"));
    expect(cellState(approved, facts({ asks: ["merge"], review: view() }))).toEqual(state("MERGE?"));
    expect(cellState({ ...approved, class: "done" }, facts({ review: view() }))).toEqual(state("MERGED"));
  });

  test("after an approval, red checks are the author's move, not CI's wait", () => {
    const red = { ...review, requestedReview: { ...requested, approvedHead: HEAD }, pr: pr(["ok", "red", "ok", "na"], "you") };
    expect(cellState(red, facts({ review: view() }))).toEqual(state("WAITING FOR", "@teammate-a"));
    const bot = { ...red, requestedReview: { ...red.requestedReview, author: "dependabot[bot]" } };
    expect(cellState(bot, facts({ review: view() }))).toEqual(state("WAITING FOR", "@dependabot"));
    // The user's own move with the checks passed keeps the followed PR's word, never CI's wait.
    expect(cellState({ ...red, pr: pr(["ok", "ok", "ok", "na"], "you") }, facts({ review: view() })).sub).not.toBe("CI");
  });

  test("a review item that waits on no one reads TODO", () => {
    expect(cellState(review, facts({ review: view() }))).toEqual(state("TODO"));
  });

  test("a taken-over review item reads as any Item: WORKING · FIXING", () => {
    const taken = { ...review, requestedReview: { ...requested, takenOver: { at: "2026-12-01T10:00:00Z", head: HEAD } }, worker: ON_HOST, pr: pr(["ok", "red", "ok", "na"]) };
    expect(cellState(taken, facts({ review: view() }))).toEqual(state("WORKING", "FIXING"));
  });

  test("cellFacts reads the engine's review view", () => {
    const sources = { asks: new Map(), hosts: [], parked: new Set<never>(), paused: false, relaying: new Set<never>() };
    const base = { id: "acme-api-482" as ItemId, next: "", worker: null, pr: null };
    expect(cellFacts({ ...base, review: { opened: true, reading: true, draftStale: false, headInFork: false } }, sources).review).toEqual({ reading: true });
    expect(cellFacts({ ...base, review: { opened: true, reading: false, waitsFor: "teammate-a", draftStale: false, headInFork: false } }, sources).review).toEqual({ reading: false, waitsFor: "teammate-a" });
    expect(cellFacts(base, sources).review).toBeUndefined();
  });
});
