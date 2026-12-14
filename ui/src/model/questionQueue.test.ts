import { describe, expect, test } from "vitest";
import type { BatchId } from "../protocol/generated/BatchId";
import type { ItemId } from "../protocol/generated/ItemId";
import type { QuestionId } from "../protocol/generated/QuestionId";
import type { Timestamp } from "../protocol/generated/Timestamp";
import type { StoredQuestion } from "./types";
import { ALL } from "./batches";
import { groupsUnderChip } from "./hud";
import { questionsFor } from "./questionColumn";
import { focusOf, focusQueue, queueItems, questionsUnderChip } from "./questionQueue";

type Q = Pick<StoredQuestion, "id" | "kind" | "item" | "status" | "askedAt"> & { evidence?: string; batch?: BatchId | null };

const ask = (id: string, item: string | null, extra: Partial<Q> = {}): Q => ({
  id: id as QuestionId,
  kind: "choice",
  item: item as ItemId | null,
  status: "open",
  askedAt: "2026-12-01T09:00:00Z" as Timestamp,
  ...extra,
});

/** The board in dispatch order: #1 and #2 not started, #3 with a Worker. */
const items = [
  { id: "acme-demo-1" as ItemId, worker: null },
  { id: "acme-demo-2" as ItemId, worker: null },
  { id: "acme-demo-3" as ItemId, worker: { state: "waiting" } },
];

describe("the focus queue (issue #13)", () => {
  test("holds the open rating Questions in dispatch order, then as asked", () => {
    const questions = [
      ask("acme-demo-2-1", "acme-demo-2", { askedAt: "2026-12-01T09:00:00Z" as Timestamp }),
      ask("acme-demo-1-2", "acme-demo-1", { askedAt: "2026-12-01T09:05:00Z" as Timestamp }),
      ask("acme-demo-1-1", "acme-demo-1", { askedAt: "2026-12-01T09:01:00Z" as Timestamp }),
    ];
    expect(focusQueue(questions, items, []).map((question) => question.id)).toEqual(["acme-demo-1-1", "acme-demo-1-2", "acme-demo-2-1"]);
  });

  test("leaves out a started Item's question, an answered one, a non-choice, a card of no Item and a card of its own id (MERGE?, ceiling)", () => {
    const questions = [
      ask("acme-demo-3-1", "acme-demo-3"),
      ask("acme-demo-1-1", "acme-demo-1", { status: "answered" }),
      ask("acme-demo-1-2", "acme-demo-1", { kind: "confirm" }),
      ask("b1-rate-1", null, { kind: "confirm" }),
      ask("acme-demo-2-1", "acme-demo-2"),
      ask("merge-acme-demo-2-abc123", "acme-demo-2"),
      ask("ceiling-acme-demo-1-1", "acme-demo-1"),
    ];
    expect(focusQueue(questions, items, []).map((question) => question.id)).toEqual(["acme-demo-2-1"]);
  });

  test("puts a skipped card at the end, in the order skipped", () => {
    const questions = [ask("acme-demo-1-1", "acme-demo-1"), ask("acme-demo-1-2", "acme-demo-1"), ask("acme-demo-2-1", "acme-demo-2")];
    const skipped = ["acme-demo-1-2", "acme-demo-1-1"] as QuestionId[];
    expect(focusQueue(questions, items, skipped).map((question) => question.id)).toEqual(["acme-demo-2-1", "acme-demo-1-2", "acme-demo-1-1"]);
  });

  test("counts its Items", () => {
    const queue = focusQueue([ask("acme-demo-1-1", "acme-demo-1"), ask("acme-demo-1-2", "acme-demo-1"), ask("acme-demo-2-1", "acme-demo-2")], items, []);
    expect(queueItems(queue)).toBe(2);
  });

  test("shows the selected Item's first card, else the queue's head", () => {
    const queue = focusQueue([ask("acme-demo-1-1", "acme-demo-1"), ask("acme-demo-2-1", "acme-demo-2"), ask("acme-demo-2-2", "acme-demo-2")], items, []);
    expect(focusOf(queue, "acme-demo-2" as ItemId)?.id).toBe("acme-demo-2-1");
    expect(focusOf(queue, "acme-demo-3" as ItemId)?.id).toBe("acme-demo-1-1");
    expect(focusOf(queue, null)?.id).toBe("acme-demo-1-1");
    expect(focusOf([], null)).toBeNull();
  });
});

describe("the batch filter on the questions (issue #13)", () => {
  const board = new Set(["acme-demo-1", "acme-demo-2", "acme-demo-3"] as ItemId[]);
  const questions = [
    ask("acme-demo-1-1", "acme-demo-1"),
    ask("acme-demo-2-1", "acme-demo-2"),
    ask("b1-rate-1", null, { kind: "confirm" }),
    ask("b2-1", null, { kind: "start", batch: "b2" as BatchId }),
    ask("setup-acme--demo-1", null),
  ];

  test("All shows every Question", () => {
    expect(questionsUnderChip(questions, { shown: ALL, cells: board, board })).toEqual(questions);
  });

  test("a batch chip shows its Items' Questions, its own cards and the cards of no batch", () => {
    const cells = new Set(["acme-demo-2"] as ItemId[]);
    expect(questionsUnderChip(questions, { shown: "b2", cells, board }).map((question) => question.id)).toEqual(["acme-demo-2-1", "b2-1", "setup-acme--demo-1"]);
  });

  test("a chip with no Item shows no Item's Question", () => {
    expect(questionsUnderChip(questions, { shown: "b3", cells: new Set(), board }).map((question) => question.id)).toEqual(["setup-acme--demo-1"]);
  });
});

describe("the column with a focus card (issue #13)", () => {
  test("shows the focus card of another Item and leaves its Item out of Open questions on", () => {
    const questions = [ask("acme-demo-1-1", "acme-demo-1"), ask("acme-demo-2-1", "acme-demo-2", { kind: "confirm" })];
    const { shown, elsewhere } = questionsFor(questions, {
      itemIds: new Set(["acme-demo-1", "acme-demo-2", "acme-demo-3"] as ItemId[]),
      selectedItemId: "acme-demo-3" as ItemId,
      batches: {},
      focusId: "acme-demo-1-1" as QuestionId,
    });
    expect(shown.map((question) => question.id)).toEqual(["acme-demo-1-1"]);
    expect(elsewhere).toEqual([{ itemId: "acme-demo-2", count: 1 }]);
  });
});

describe("the reactor under a chip (issue #13)", () => {
  test("counts the chip's cells, and the whole workspace under All", () => {
    const all = { "needs-you": 39, working: 1, waits: 3, problem: 0, done: 2 };
    expect(groupsUnderChip(all, [], ALL)).toBe(all);
    expect(groupsUnderChip(all, [{ label: "QUESTION" }, { label: "WORKING" }], "b2")).toMatchObject({ "needs-you": 1, working: 1 });
  });
});

// The Review desk (board R.5): the Review cards wait one at a time in the focus queue, under the Reviews chip only.
describe("the Review cards (the Review desk)", () => {
  const reviews = "b7" as BatchId;
  const review = (item: string, askedAt: string) => ask(`review-${item}-4f1c2a9b7e3d`, item, { kind: "review", askedAt: askedAt as Timestamp });
  const reviewItems = [
    { id: "acme-api-482" as ItemId, worker: null },
    { id: "acme-api-497" as ItemId, worker: null },
  ];

  test("a review card is in the focus queue", () => {
    const questions = [review("acme-api-497", "2026-12-01T09:00:00Z"), review("acme-api-482", "2026-12-01T09:05:00Z"), ask("acme-api-482-1", "acme-api-482", { kind: "confirm" })];
    expect(focusQueue(questions, reviewItems, []).map((question) => question.id)).toEqual(["review-acme-api-482-4f1c2a9b7e3d", "review-acme-api-497-4f1c2a9b7e3d"]);
    expect(focusQueue([review("acme-api-482", "2026-12-01T09:00:00Z")].map((question) => ({ ...question, status: "answered" as const })), reviewItems, [])).toEqual([]);
  });

  const questions = [review("acme-api-482", "2026-12-01T09:00:00Z"), ask("acme-demo-2-1", "acme-demo-2")];
  const board = new Set(["acme-demo-2"] as ItemId[]);

  test("a review card passes the Reviews chip", () => {
    expect(questionsUnderChip(questions, { shown: reviews, cells: new Set(), board, reviews }).map((question) => question.id)).toEqual(["review-acme-api-482-4f1c2a9b7e3d"]);
  });

  test("a review card does not pass the Sprint chip", () => {
    expect(questionsUnderChip(questions, { shown: "b2", cells: board, board, reviews }).map((question) => question.id)).toEqual(["acme-demo-2-1"]);
  });

  // The desk takes a review item's other cards (a MERGE?, a setup card) over under the Reviews chip (Task 14).
  test("a review item's other card passes the Reviews chip and All, never another chip", () => {
    const merge = ask("acme-api-482-merge-1", "acme-api-482", { kind: "choice" });
    const withMerge = [...questions, merge];
    const reviewIds = new Set(["acme-api-482"] as ItemId[]);
    const under = (shown: string) => questionsUnderChip(withMerge, { shown, cells: shown === reviews ? new Set() : board, board, reviews, reviewItems: reviewIds }).map((question) => question.id);
    expect(under(reviews)).toEqual(["review-acme-api-482-4f1c2a9b7e3d", "acme-api-482-merge-1"]);
    expect(under(ALL)).toEqual(["acme-demo-2-1", "acme-api-482-merge-1"]);
    expect(under("b2")).toEqual(["acme-demo-2-1"]);
  });

  test("a review card does not pass the All chip", () => {
    expect(questionsUnderChip(questions, { shown: ALL, cells: board, board, reviews }).map((question) => question.id)).toEqual(["acme-demo-2-1"]);
  });

  // Board R.7: APPROVE n's confirm card (`<batch>-approve-<k>`, a choice of no Item) belongs to the desk.
  test("the confirm card shows only under the Reviews chip", () => {
    const lane = ask("b7-approve-1", null, { kind: "choice" });
    const withLane = [...questions, lane];
    const under = (shown: string) => questionsUnderChip(withLane, { shown, cells: shown === reviews ? new Set() : board, board, reviews }).map((question) => question.id);
    expect(under(reviews)).toContain("b7-approve-1");
    expect(under(ALL)).not.toContain("b7-approve-1");
    expect(under("b2")).not.toContain("b7-approve-1");
  });
});
