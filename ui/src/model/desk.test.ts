import { describe, expect, it } from "vitest";
import type { CellState } from "./cell";
import type { ItemId } from "../protocol/generated/ItemId";
import type { QuestionId } from "../protocol/generated/QuestionId";
import type { RequestedReview } from "../protocol/generated/RequestedReview";
import type { ReviewItemView } from "../protocol/generated/ReviewItemView";
import { desk, deskRowsShown, deskWords, type DeskItem, type DeskQuestion } from "./desk";

const HEAD = "4f1c2a9b7e3d4f1c2a9b7e3d4f1c2a9b7e3d4f1c";
const OLDER = "9e8d7c6b5a49382716059f8e7d6c5b4a39281706";

const bump = (overrides: Partial<RequestedReview> = {}): RequestedReview => ({
  author: "dependabot[bot]",
  authorIsBot: true,
  createdAt: "2026-12-01T08:00:00.000Z",
  head: HEAD,
  base: "main",
  draft: false,
  changes: { head: HEAD, kind: "bump", additions: 10, deletions: 4, files: 2, filesComplete: true, botCommitsOnly: true, major: false, security: false, bumpFiles: "lock", devDependencies: false },
  read: { head: HEAD, summary: "A patch bump.", risk: "low", proposed: "approve", byRule: true, at: "2026-12-01T09:00:00.000Z" },
  ...overrides,
});

const view = (overrides: Partial<ReviewItemView> = {}): ReviewItemView => ({
  opened: true,
  reading: false,
  draftStale: false,
  headInFork: false,
  lane: { inLane: false, approvesByItself: false, sending: false },
  ...overrides,
});

const inLane = (overrides: Partial<NonNullable<ReviewItemView["lane"]>> = {}) => view({ lane: { inLane: true, approvesByItself: false, sending: false, ...overrides } });

function item(n: number, requested: RequestedReview, review: ReviewItemView, extra: Partial<DeskItem> = {}): DeskItem {
  return { id: `acme-web-app-${n}` as ItemId, repo: "acme/web-app", n, title: `PR ${n}`, class: "in-review", batch: "b7", requestedReview: requested, review, ...extra };
}

const state = (word: CellState["word"], sub: CellState["sub"] = null): CellState => ({ word, sub, badge: null });

const card = (n: number, proposed: DeskQuestion["proposed"] = "approve"): DeskQuestion => ({
  id: `review-acme-web-app-${n}-4f1c2a9b7e3d` as QuestionId,
  kind: "review",
  item: `acme-web-app-${n}` as ItemId,
  status: "open",
  proposed,
});

const cellsOf = (entries: [number, CellState][]) => new Map(entries.map(([n, cell]) => [`acme-web-app-${n}` as ItemId, cell]));

describe("desk", () => {
  it("the head shows only while reads run", () => {
    const items = [item(1, bump(), inLane()), item(2, bump(), view({ reading: true })), item(3, bump(), view({ lane: { inLane: false, hold: "majorBump", approvesByItself: false, sending: false } }))];
    expect(desk(items, [], "b7", new Map()).head).toBe("Reading 2 of 3");
    expect(desk(items.slice(0, 1), [], "b7", new Map()).head).toBeNull();
  });

  it("held rows are oldest first with their reason", () => {
    const held = (n: number, at: string, hold: NonNullable<NonNullable<ReviewItemView["lane"]>["hold"]>) =>
      item(n, bump({ createdAt: at }), view({ lane: { inLane: false, hold, approvesByItself: false, sending: false } }));
    const view_ = desk([held(1, "2026-12-03T00:00:00Z", "checksNotGreen"), held(2, "2026-12-01T00:00:00Z", "majorBump")], [card(1, "takeOver"), card(2)], "b7", cellsOf([[1, state("REVIEW?")], [2, state("REVIEW?")]]));
    expect(view_.oneAtATime.map((row) => row.id)).toEqual(["acme-web-app-2", "acme-web-app-1"]);
    expect(view_.oneAtATime.map((row) => [row.hold, row.proposed])).toEqual([
      ["Major-version bump.", "Proposed: approve"],
      ["Checks not green.", "Proposed: take over"],
    ]);
    expect(view_.oneAtATime[0]!.question).toBe("review-acme-web-app-2-4f1c2a9b7e3d");
  });

  // Board R.7: APPROVE n is pressed while its confirm card is open, and the lane's line says how the newest one ended.
  it("the open confirm card and the last confirm's result", () => {
    const rows = [{ item: "acme-web-app-1", repo: "acme/web-app", n: 1, title: "PR 1", head: HEAD }];
    const lane = (id: string, status: string, result?: string): DeskQuestion => ({
      id: id as QuestionId,
      kind: "choice",
      item: null,
      status,
      askedAt: `2026-12-01T09:0${id.slice(-1)}:00.000Z`,
      lane: { rows, line: "1 approval.", ...(result === undefined ? {} : { result }) },
    });
    const items = [item(1, bump(), inLane())];
    expect(desk(items, [lane("b7-approve-1", "open")], "b7", new Map())).toMatchObject({ laneCard: "b7-approve-1", result: null });
    expect(desk(items, [lane("b7-approve-1", "answered", "1 approved")], "b7", new Map())).toMatchObject({ laneCard: null, result: "1 approved." });
    expect(desk(items, [lane("b2-approve-1", "open")], "b7", new Map())).toMatchObject({ laneCard: null, result: null });
  });

  // Board R.7's after-Confirm desk: a failed row stays in the lane and says why, in the engine's words.
  it("a lane row whose approval failed says why", () => {
    const failed = item(1, bump(), inLane({ failed: "could not send the review: Review Can not approve your own pull request" }));
    const [row] = desk([failed], [], "b7", new Map()).lane;
    expect(row).toMatchObject({
      line: "dependabot · ",
      hold: "Could not send the review: Review Can not approve your own pull request.",
      proposed: null,
      phoneLine: "web-app #1 · dependabot · Could not send the review: Review Can not approve your own pull request.",
      phoneHold: true,
      outOfLane: true,
    });
  });

  it("approve n counts only the ask me rows", () => {
    const items = [item(1, bump(), inLane()), item(2, bump(), inLane({ approvesByItself: true })), item(3, bump(), inLane({ sending: true })), item(4, bump(), inLane())];
    const shown = desk(items, [], "b7", new Map());
    expect(shown.lane).toHaveLength(4);
    expect(shown.approve).toBe(2);
  });

  it("an unstarted row is in no part", () => {
    const shown = desk([item(1, bump(), view({ opened: false, lane: undefined }))], [], "b7", new Map());
    expect([...shown.lane, ...shown.oneAtATime, ...shown.answered]).toEqual([]);
  });

  it("a row of another batch, or no review item, is in no part", () => {
    const other = { ...item(1, bump(), inLane()), batch: "b2" };
    const plain = { ...item(2, bump(), inLane()), requestedReview: undefined };
    const shown = desk([other, plain], [], "b7", new Map());
    expect(shown.lane).toEqual([]);
  });

  it("a lane row says what its facts are", () => {
    const docs = bump({ author: "teammate-b", authorIsBot: false, changes: { head: HEAD, kind: "docs", additions: 2, deletions: 2, files: 1, filesComplete: true, botCommitsOnly: false }, read: { head: HEAD, summary: "Fixes two dead links. Nothing else.", risk: "low", proposed: "approve", at: "2026-12-01T09:00:00.000Z" } });
    const tests = bump({ author: "teammate-a", changes: { head: HEAD, kind: "tests", additions: 9, deletions: 9, files: 3, filesComplete: true, botCommitsOnly: false }, read: { head: HEAD, summary: "A rename.", risk: "low", at: "2026-12-01T09:00:00.000Z" } });
    const both = bump({ changes: { ...bump().changes!, bumpFiles: "manifestAndLock" } });
    const dev = bump({ changes: { ...bump().changes!, devDependencies: true } });
    const shown = desk([item(1, bump(), inLane()), item(2, docs, inLane()), item(3, tests, inLane()), item(4, both, inLane()), item(5, dev, inLane())], [], "b7", new Map());
    expect(shown.lane.map((row) => row.line)).toEqual([
      "dependabot · Bump, lock file only · checks green · read by rule",
      "teammate-b · Docs only, +2 −2 · checks green · read: fixes two dead links",
      "teammate-a · Tests only, 3 files, +9 −9 · checks green · read: a rename",
      "dependabot · Bump, manifest and lock file · checks green · read by rule",
      "dependabot · Bump, dev dependencies, lock file only · checks green · read by rule",
    ]);
    expect(shown.lane[0]!.phoneLine).toBe("web-app #1 · dependabot · Bump, lock file only");
    expect(shown.lane[0]!.place).toBe("web-app #1");
    expect(shown.lane[0]!.outOfLane).toBe(true);
    expect(shown.lane[0]!.skip).toBe(true);
  });

  it("a reading row says Jarvis reads it", () => {
    const [row] = desk([item(1, bump({ read: undefined }), view({ reading: true }))], [], "b7", cellsOf([[1, state("TODO", "READING")]])).oneAtATime;
    expect(row!.line).toBe("dependabot · ");
    expect(row!.proposed).toBe("Jarvis reads it now.");
    expect(row!.word).toEqual({ word: "TODO", sub: "READING", look: "idle" });
  });

  it("an answered row shows its words (WAITING FOR · @login, WAITING FOR · CI, MERGE?, MERGED)", () => {
    const verdict = (event: "approve" | "requestChanges") => ({ event, commit: HEAD });
    const items = [
      item(1, bump({ author: "teammate-a", verdict: verdict("requestChanges") }), view({ answered: true, waitsFor: "teammate-a", lane: { inLane: false, approvesByItself: false, sending: false } })),
      item(2, bump({ verdict: verdict("approve"), approvedHead: HEAD }), view({ answered: true })),
      item(3, bump({ verdict: verdict("approve"), approvedHead: HEAD }), view({ answered: true })),
      item(4, bump({ verdict: verdict("approve"), approvedHead: HEAD }), view({ lane: undefined }), { class: "done" }),
    ];
    const cells = cellsOf([
      [1, state("WAITING FOR", "@teammate-a")],
      [2, state("WAITING FOR", "CI")],
      [3, state("MERGE?")],
      [4, state("MERGED")],
    ]);
    const shown = desk(items, [], "b7", cells);
    expect(shown.oneAtATime).toEqual([]);
    expect(shown.answered.map((row) => row.word)).toEqual([
      { word: "WAITING FOR", sub: "@teammate-a", look: "others" },
      { word: "WAITING FOR", sub: "CI", look: "others" },
      { word: "MERGE?", sub: null, look: "merge" },
      { word: "MERGED", sub: null, look: "merged" },
    ]);
    expect(shown.answered.map((row) => row.skip)).toEqual([true, true, true, false]);
  });

  it("answered rows go by who acts: Jarvis, another, you, then the merged ones", () => {
    const answered = (n: number) => item(n, bump({ verdict: { event: "approve", commit: HEAD }, approvedHead: HEAD, createdAt: `2026-12-0${n}T00:00:00Z` }), view({ answered: true }));
    const cells = cellsOf([
      [1, state("MERGED")],
      [2, state("MERGE?")],
      [3, state("WAITING FOR", "CI")],
      [4, state("WORKING", "FIXING")],
    ]);
    expect(desk([1, 2, 3, 4].map(answered), [], "b7", cells).answered.map((row) => row.word?.word)).toEqual(["WORKING", "WAITING FOR", "MERGE?", "MERGED"]);
  });

  it("a new request round at the same head is one at a time until the engine says it is answered", () => {
    // Final review F6: the author asked again with no push. The verdict still names the head, but the engine asks a new card.
    const asked = bump({ verdict: { event: "requestChanges", commit: HEAD } });
    expect(desk([item(1, asked, view())], [card(1)], "b7", new Map()).oneAtATime).toHaveLength(1);
    expect(desk([item(1, asked, view({ answered: true }))], [], "b7", new Map()).answered).toHaveLength(1);
  });

  it("a verdict of an older head does not answer the row Start opened again", () => {
    const shown = desk([item(1, bump({ verdict: { event: "approve", commit: OLDER } }), view())], [], "b7", new Map());
    expect(shown.oneAtATime).toHaveLength(1);
  });

  it("a merged row the user never answered and a skipped row are in no part", () => {
    const shown = desk([item(1, bump(), view({ lane: undefined }), { class: "done" }), item(2, bump({ verdict: { event: "approve", commit: HEAD } }), view({ lane: undefined }), { class: "skipped" })], [], "b7", new Map());
    expect([...shown.lane, ...shown.oneAtATime, ...shown.answered]).toEqual([]);
  });

  it("a deep review row reads WORKING · DEEP REVIEW", () => {
    const deep = bump({ author: "teammate-a", deep: { head: HEAD, state: "running", worktree: "/w" } });
    const [row] = desk([item(1, deep, view())], [], "b7", cellsOf([[1, state("WORKING", "DEEP REVIEW")]])).oneAtATime;
    expect(row!.word).toEqual({ word: "WORKING", sub: "DEEP REVIEW", look: "working" });
    expect(row!.proposed).toBe("Deep review runs.");
    expect(row!.phoneLine).toBe("web-app #1 · teammate-a");
  });

  it("a taken-over row reads WORKING · FIXING", () => {
    const taken = bump({ takenOver: { at: "2026-12-01T10:00:00Z", head: HEAD } });
    const shown = desk([item(1, taken, view({ lane: undefined }))], [], "b7", cellsOf([[1, state("WORKING", "FIXING")]]));
    const [row] = shown.answered;
    expect(row!.word).toEqual({ word: "WORKING", sub: "FIXING", look: "working" });
    expect(row!.proposed).toBe("Taken over: the Worker fixes the checks on the bot's branch.");
    expect(row!.phoneLine).toBe("web-app #1 · taken over");
    expect(row!.skip).toBe(false);
  });

  // Task 19b (board R.8): the same taken-over PR has a cell under All and, under the Reviews chip, a desk row.
  it("a taken-over item is a desk row under the reviews chip", () => {
    const taken = bump({ takenOver: { at: "2026-12-01T10:00:00Z", head: HEAD } });
    const shown = desk([item(1, taken, view({ lane: undefined, opened: false }))], [], "b7", cellsOf([[1, state("WORKING", "FIXING")]]));
    expect(shown.answered.map((row) => row.id)).toEqual(["acme-web-app-1"]);
    expect([...shown.lane, ...shown.oneAtATime]).toEqual([]);
  });

  // Task 19b (board R.6): a ready draft's row counts its findings, all of them, the ones with no line too.
  it("a ready draft's row says the deep review is done", () => {
    const draft = { summary: "4 findings.", threads: [], proposed: "comment" as const, findings: 4 };
    const ready = bump({ deep: { head: HEAD, state: "ready", worktree: "gh-1-deep", draft } });
    const [row] = desk([item(1, ready, view())], [card(1, "comment")], "b7", cellsOf([[1, state("REVIEW?")]])).oneAtATime;
    expect(row!.proposed).toBe("Deep review done: 4 findings. The draft waits on the card.");
  });
});

describe("deskWords", () => {
  it("each word has its look by who acts", () => {
    expect(deskWords(state("REVIEW?")).look).toBe("review");
    expect(deskWords(state("BLOCKED")).look).toBe("blocked");
    expect(deskWords(state("TODO")).look).toBe("idle");
  });
});

describe("deskRowsShown", () => {
  it("shows two rows one at a time while the answered part is open on a desktop (board R.4)", () => {
    expect(deskRowsShown({ wide: true, answeredOpen: false })).toEqual({ lane: 7, oneAtATime: 4, answered: 7 });
    expect(deskRowsShown({ wide: true, answeredOpen: true })).toEqual({ lane: 7, oneAtATime: 2, answered: 7 });
    expect(deskRowsShown({ wide: false, answeredOpen: true })).toEqual({ lane: 3, oneAtATime: 2, answered: 3 });
  });
});
