import { describe, expect, test } from "vitest";
import batchJson from "../../../fixtures/samples/batch.json";
import type { Batch } from "../protocol/generated/Batch";
import type { Class } from "../protocol/generated/Class";
import { ALL, LOOSE, batchChips, batchMark, batchNameFor, chipFor, inHive, reviewsBatch, shownChip, underChip } from "./batches";

const sample = batchJson as unknown as Batch;

/** Board 5.1's batches: epic #40 and iteration 12, open; a done one; a closed one. */
const batch = (id: string, name: string, beganAt: number, state: Batch["state"] = "open", more: Partial<Batch> = {}): Batch => ({ ...sample, id, name, beganAt, state, ...more });
const workspace = {
  batches: {
    b2: batch("b2", "iteration 12", 2, "open", { source: { type: "iteration", project: "acme/6" }, iteration: 12 }),
    b1: batch("b1", "epic #40", 1, "open", { source: { type: "epic", ref: "acme/demo#40" }, iteration: null }),
    b3: batch("b3", "label docs", 3, "done", { source: { type: "label", repo: "acme/demo", label: "docs" }, iteration: null }),
    b4: batch("b4", "old list", 0, "closed"),
  },
};

const items = (batchId: string | undefined, classes: readonly Class[]) => classes.map((itemClass) => ({ ...(batchId === undefined ? {} : { batch: batchId }), class: itemClass }));

const ITEMS = [
  ...items("b1", ["done", "done", "done", "done", "todo", "todo", "in-review", "todo", "todo"]),
  ...items("b2", ["done", "done", "todo", "todo", "todo", "todo"]),
  // Board 6.3: a done batch's Items ended, merged or skipped.
  ...items("b3", ["done", "skipped"]),
  ...items(undefined, ["todo", "todo"]),
  // An Item a closed batch keeps (it ended) is out of the hive (P3 Task 6).
  ...items("b4", ["done"]),
];

/** The engine's views (Ruling R15): each batch's ended Items, merged, skipped or left blocked. */
const VIEWS = { b1: { ended: 4 }, b2: { ended: 2 }, b3: { ended: 2 } };

describe("batchChips", () => {
  test("the_chips_are_all_each_batch_and_loose_with_counts", () => {
    // In the order the batches began; the closed batch has no chip.
    // Each with its short words for a phone (board 5.1's phone: no counts, an iteration as "iter <n>").
    expect(batchChips(workspace, ITEMS, VIEWS)).toEqual([
      { value: ALL, label: "All", short: "All", tone: "live" },
      // Issue #35: a batch's chip names its batch, so its cog opens that batch's menu.
      { value: "b1", label: "epic #40 · 4/9", short: "epic #40", tone: "live", batch: "epic #40" },
      { value: "b2", label: "iteration 12 · 2/6", short: "iter 12", tone: "live", batch: "iteration 12" },
      { value: "b3", label: "label docs · 2/2 · done", short: "label docs · done", tone: "done", batch: "label docs" },
      { value: LOOSE, label: "loose · 2", short: "loose", tone: "live" },
    ]);
  });

  // Ruling R15 (board 6.3: `9/9 · done` with 8 merged and 1 skipped): the first number is the batch's ended Items, the
  // engine's (a left-blocked Item counts, which its class does not tell).
  test("a_chip_counts_its_ended_items", () => {
    const b1 = { b1: workspace.batches.b1 };
    const five = items("b1", ["done", "skipped", "todo", "in-review", "blocked"]);
    expect(batchChips({ batches: b1 }, five, { b1: { ended: 3 } })[1]?.label).toBe("epic #40 · 3/5");
    expect(batchChips({ batches: b1 }, five, undefined)[1]?.label).toBe("epic #40 · 0/5");
    // Ruling R41: the engine's count leaves the epic's own Item out (board 6.3: `9/9`).
    expect(batchChips({ batches: b1 }, five, { b1: { ended: 3, items: 4 } })[1]?.label).toBe("epic #40 · 3/4");
  });

  test("a_workspace_with_no_batch_has_no_chips", () => {
    expect(batchChips({ batches: {} }, items(undefined, ["todo"]), {})).toEqual([]);
    expect(batchChips({ batches: { b4: workspace.batches.b4 } }, items(undefined, ["todo"]), {})).toEqual([]);
    expect(batchChips(null, [], {})).toEqual([]);
  });

  // I3: one batch alone still shows its progress, and its green chip once done (D9).
  test("one_batch_alone_shows_its_chip", () => {
    expect(batchChips({ batches: { b1: workspace.batches.b1 } }, items("b1", ["todo", "done"]), { b1: { ended: 1 } }).map((chip) => chip.label)).toEqual(["All", "epic #40 · 1/2"]);
    expect(batchChips({ batches: { b3: workspace.batches.b3 } }, items("b3", ["done", "skipped"]), VIEWS).map((chip) => [chip.label, chip.tone])).toEqual([
      ["All", "live"],
      ["label docs · 2/2 · done", "done"],
    ]);
    expect(batchChips({ batches: { b1: workspace.batches.b1 } }, [...items("b1", ["todo", "done"]), ...items(undefined, ["todo"])], { b1: { ended: 1 } }).map((chip) => chip.label)).toEqual(["All", "epic #40 · 1/2", "loose · 1"]);
  });

  test("no_loose_item_no_loose_chip", () => {
    expect(batchChips(workspace, items("b1", ["todo"]), {}).map((chip) => chip.label)).toEqual(["All", "epic #40 · 0/1", "iteration 12 · 0/0", "label docs · 0/0 · done"]);
  });
});

describe("the filter", () => {
  test("a_chip_filters_the_hive", () => {
    const chip = chipFor(workspace);
    const cells = ITEMS.map((item, index) => ({ id: index, chip: chip(item) }));
    expect(underChip(cells, ALL)).toHaveLength(ITEMS.length);
    expect(underChip(cells, "b1").map((cell) => cell.id)).toEqual([0, 1, 2, 3, 4, 5, 6, 7, 8]);
    expect(underChip(cells, LOOSE).map((cell) => cell.id)).toEqual([17, 18, 19]);
  });

  // P3 Task 6: Close the batch drops a done batch's Items from the hive; they stay in the store.
  test("an_item_of_a_closed_batch_is_out_of_the_hive", () => {
    const hive = ITEMS.filter(inHive(workspace));
    expect(hive).toHaveLength(ITEMS.length - 1);
    expect(hive.some((item) => "batch" in item && item.batch === "b4")).toBe(false);
  });

  test("a_chip_whose_batch_went_away_falls_back_to_all", () => {
    const chips = batchChips(workspace, ITEMS, VIEWS);
    expect(shownChip(chips, "b2")).toBe("b2");
    expect(shownChip(chips, "b4")).toBe(ALL);
    expect(shownChip(chips, "b9")).toBe(ALL);
    expect(shownChip([], LOOSE)).toBe(ALL);
  });
});

describe("batchNameFor", () => {
  // Parity M5 (boards 5.14, 5.1, 4.5): the Item panel's batch chip says what the cell's chip filter says.
  test("an_item_names_its_batch_or_loose_as_its_chip_does", () => {
    const name = batchNameFor(workspace);
    expect(name({ batch: "b1" })).toBe("epic #40");
    expect(name({ batch: "b3" })).toBe("label docs");
    expect(name({})).toBe("loose");
    // A closed batch has no chip: its running Items go on as loose work (the cell is under the loose chip).
    expect(name({ batch: "b4" })).toBe("loose");
    expect(name({ batch: "b9" })).toBe("loose");
    expect(batchNameFor(null)({ batch: "b1" })).toBe("loose");
  });
});

describe("batchMark", () => {
  test("each_cell_carries_its_batch_mark", () => {
    expect(batchMark({ batchMark: "E40" })).toBe("E40");
    expect(batchMark({ batchMark: null })).toBe("LOOSE");
    // No view of the Item in the snapshot: no mark line.
    expect(batchMark(undefined)).toBeNull();
  });
});

// The Review desk (board R.0): a review item's words show on its desk row, never in a hive cell; a taken-over one has a cell.
describe("a review item in the hive", () => {
  const reviews = { batches: { b7: batch("b7", "Reviews", 4, "open", { source: { type: "reviews" }, iteration: null }) } };
  const requested = { author: "dependabot[bot]", authorIsBot: true, createdAt: "2026-12-01T09:00:00Z", head: "a".repeat(40), base: "main", draft: false };

  test("a review item has no hive cell", () => {
    expect(inHive(reviews)({ batch: "b7", requestedReview: requested })).toBe(false);
    expect(inHive(reviews)({ batch: "b7", requestedReview: { ...requested, takenOver: { at: "2026-12-01T10:00:00Z", head: "a".repeat(40) } } })).toBe(true);
    expect(inHive(reviews)({ batch: "b7" })).toBe(true);
  });

  test("the Reviews chip still counts its review items", () => {
    const three = [0, 1, 2].map(() => ({ batch: "b7", class: "in-review" as Class, requestedReview: requested }));
    expect(batchChips(reviews, three, undefined)[1]?.label).toBe("Reviews · 0/3");
  });

  // Task 19b (boards R.3 and R.6, "Reviews · 0/27"): the Reviews batch never ends, so its chip counts its newest round.
  test("the chip counts the round not the batch life", () => {
    const many = Array.from({ length: 40 }, () => ({ batch: "b7", class: "in-review" as Class, requestedReview: requested }));
    const views = { b7: { ended: 31, items: 40, round: { startedAt: "2026-12-01T09:00:00Z", ended: false, count: 27, endedCount: 3 } } };
    expect(batchChips(reviews, many, views)[1]?.label).toBe("Reviews · 3/27");
  });

  // Task 19b (board R.8): a taken-over PR runs a Worker, so it has a cell under All; under the Reviews chip it is a desk row.
  test("a taken-over item has a cell in the hive under all", () => {
    const taken = { batch: "b7", requestedReview: { ...requested, takenOver: { at: "2026-12-01T10:00:00Z", head: "a".repeat(40) } } };
    expect(inHive(reviews)(taken)).toBe(true);
    expect(underChip([{ chip: chipFor(reviews)(taken) }], ALL)).toHaveLength(1);
  });

  test("reviewsBatch names the open Reviews batch", () => {
    expect(reviewsBatch(reviews)).toBe("b7");
    expect(reviewsBatch(workspace)).toBeNull();
    expect(reviewsBatch({ batches: { b7: { ...reviews.batches.b7, state: "closed" } } })).toBeNull();
  });
});
