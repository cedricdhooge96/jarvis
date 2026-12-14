import { describe, expect, test } from "vitest";
import type { Batch } from "../protocol/generated/Batch";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import { batchEntries, closeWords, keptAsOpened, listed, refusedBatch, removeWords, reportToOpen } from "./batchMenu";
import { inboxBatchSettings } from "./inboxDocs";

const batch = (fields: Partial<Batch> & Pick<Batch, "id" | "name">): Batch => ({
  mark: "E40",
  source: { type: "epic", ref: "acme/demo#40" },
  iteration: null,
  state: "open",
  newItems: "ask",
  repos: ["acme/demo"],
  beganAt: 1,
  ...fields,
});

const WORKSPACE = {
  batches: {
    b2: batch({ id: "b2", name: "epic #40", beganAt: 2, boardError: "the epic is gone" }),
    b3: batch({ id: "b3", name: "fixes list", source: { type: "list", refs: ["acme/demo#98"] }, state: "done", beganAt: 1 }),
    run: batch({ id: "run", name: "iteration 12", source: { type: "iteration", project: "acme/6", query: "iteration:@current" }, iteration: 12, beganAt: 3 }),
    b1: batch({ id: "b1", name: "old", state: "closed", beganAt: 0 }),
  },
};

const ITEMS = [
  { batch: "b2", class: "done" as const },
  { batch: "b2", class: "todo" as const },
  { batch: "b2", class: "in-review" as const },
  { batch: "b3", class: "done" as const },
  { batch: "run", class: "skipped" as const },
];

const doc = (id: string, fields: Record<string, unknown>): InboxEntry =>
  ({ id, at: "2026-10-30T09:00:00Z", doneAt: null, note: null, ...fields }) as unknown as InboxEntry;

describe("the Batches list and each batch's menu (Ruling R19)", () => {
  test("one entry per batch with a chip, in the order they began, with its word, its board error and its settings", () => {
    const entries = batchEntries({ workspace: WORKSPACE, items: ITEMS, batchViews: { b3: { allDone: false, items: 1, ended: 1, leftBlocked: 0 }, b2: { allDone: false, items: 3, ended: 1, leftBlocked: 0 }, run: { allDone: true, items: 1, ended: 1, leftBlocked: 0 } }, reports: { b3: {} as never, run: {} as never }, inbox: [] });
    expect(entries.map(({ id, label, tone, word, report }) => ({ id, label, tone, word, report }))).toEqual([
      { id: "b3", label: "fixes list · 1/1 · done", tone: "done", word: "done", report: "shown" },
      { id: "b2", label: "epic #40 · 1/3", tone: "live", word: null, report: null },
      { id: "run", label: "iteration 12 · 1/1", tone: "live", word: "all done for now", report: "on-close" },
      // Issue #14: a closed batch has no chip over the hive, but stays in the list, last, for its Remove.
      { id: "b1", label: "old · closed", tone: "live", word: "closed", report: null },
    ]);
    expect(entries[1]).not.toHaveProperty("agentsAtOnce");
    expect(entries[1]).toMatchObject({ boardError: "the epic is gone", newItems: "ask", leaving: { workers: 0, started: 0, waiting: 2, blocked: 0, questions: 0 }, closing: false, note: null });
  });

  // Issue #35: a live batch's menu opens from the cog on its chip over the hive; the right column lists the batches with a
  // report (done, all done for now) and the closed ones (their Remove).
  test("the right column lists the batches with a report and the closed ones", () => {
    const entries = batchEntries({ workspace: WORKSPACE, items: ITEMS, batchViews: { run: { allDone: true, items: 1, ended: 1, leftBlocked: 0 } }, reports: { b3: {} as never, run: {} as never }, inbox: [] });
    expect(entries.filter(listed).map(({ id }) => id)).toEqual(["b3", "run", "b1"]);
  });

  test("an untaken change shows at once; a taken change's note says why it was refused", () => {
    const inbox = [
      doc("1-batchSettings-a", { kind: "batchSettings", batch: "b2", newItems: "ask", close: false, doneAt: "2026-10-30T09:00:01Z", note: "no open batch has this id" }),
      doc("2-batchSettings-b", { kind: "batchSettings", batch: "b2", newItems: "start", close: true }),
    ];
    const [, epic] = batchEntries({ workspace: WORKSPACE, items: ITEMS, batchViews: {}, reports: {}, inbox });
    expect(epic).toMatchObject({ newItems: "start", closing: true, note: { id: "1-batchSettings-a", text: "no open batch has this id" } });
  });

  test("a done batch's report opens once: the first done batch whose report was not shown yet", () => {
    const entries = batchEntries({ workspace: WORKSPACE, items: ITEMS, batchViews: {}, reports: { b3: {} as never }, inbox: [] });
    expect(reportToOpen(entries, new Set())).toBe("b3");
    expect(reportToOpen(entries, new Set(["b3"]))).toBeNull();
  });

  test("a refused new batch says so with the engine's note; a made one or one not taken yet says nothing", () => {
    const refused = doc("5-newBatch-x", { kind: "newBatch", source: { type: "epic", ref: "acme/demo#52" }, name: null, doneAt: "2026-10-30T09:00:01Z", note: "not a source: acme/demo#52" });
    expect(refusedBatch([refused])).toEqual({ id: "5-newBatch-x", text: "New batch epic #52 not made: not a source: acme/demo#52" });
    expect(refusedBatch([{ ...refused, batch: "b4", note: null } as InboxEntry])).toBeNull();
    expect(refusedBatch([{ ...refused, doneAt: null, note: null } as InboxEntry])).toBeNull();
  });

  test("close asks first while Items are not done: what stops, then what goes on (issue #14, Rulings R16, R12)", () => {
    const none = { workers: 0, started: 0, waiting: 0, blocked: 0, questions: 0 };
    expect(closeWords(none, false)).toBeNull();
    expect(closeWords({ ...none, workers: 1 }, false)).toBe("1 Worker runs on as loose work.");
    expect(closeWords({ ...none, started: 2 }, false)).toBe("2 Items with a PR go on as loose work.");
    // The issue's example: what stops first, then each group, then the Questions that stay.
    expect(closeWords({ workers: 2, started: 0, waiting: 74, blocked: 0, questions: 87 }, false)).toBe(
      "Jarvis stops the start of 74 Items. 2 Workers run on as loose work. 74 Items wait for your Yes. 87 open Questions stay.",
    );
    expect(closeWords({ ...none, waiting: 1, blocked: 2 }, false)).toBe(
      "Jarvis stops the start of 3 Items. 1 Item waits for your Yes. 2 blocked Items stay blocked, as loose work.",
    );
    expect(closeWords({ ...none, waiting: 1, questions: 1 }, false)).toBe("Jarvis stops the start of 1 Item. 1 Item waits for your Yes. 1 open Question stays.");
  });

  test("a close that drops the Questions stops the rating and the start: the Items stay in the closed batch, their Questions go", () => {
    const none = { workers: 0, started: 0, waiting: 0, blocked: 0, questions: 0 };
    expect(closeWords({ workers: 2, started: 0, waiting: 72, blocked: 2, questions: 87 }, true)).toBe(
      "Jarvis stops the rating and the start of 74 Items: they stay in the closed batch. 2 Workers run on as loose work. 87 open Questions go.",
    );
    expect(closeWords({ ...none, waiting: 1 }, true)).toBe("Jarvis stops the rating and the start of 1 Item: it stays in the closed batch.");
  });

  test("an entry counts its Items that leave on a close: Workers, PRs, not started, blocked, and the open Questions of those not started", () => {
    const items = [
      { id: "i1", batch: "b2", class: "todo" as const, worker: { name: "gh-1", host: "This machine", state: "working" as const }, pr: null },
      { id: "i2", batch: "b2", class: "in-review" as const, worker: { name: "gh-2", host: "This machine", state: "done" as const }, pr: { number: 9, review: null, gates: ["ok", "ok", "ok", "na"] as never } },
      { id: "i3", batch: "b2", class: "todo" as const, worker: null, pr: null },
      { id: "i4", batch: "b2", class: "blocked" as const, worker: null, pr: null },
      { id: "i5", batch: "b2", class: "done" as const, worker: null, pr: null },
      // Issue #14: an ended Item whose Worker is live leaves too, so none stays in a closed batch.
      { id: "i6", batch: "b2", class: "done" as const, worker: { name: "gh-6", host: "This machine", state: "working" as const }, pr: null },
    ];
    const questions = [{ item: "i3" }, { item: "i3" }, { item: "i4" }, { item: "i1" }, { item: null }];
    const [epic] = batchEntries({ workspace: { batches: { b2: WORKSPACE.batches.b2 } }, items: items as never, questions, batchViews: {}, reports: {}, inbox: [] });
    expect(epic?.leaving).toEqual({ workers: 2, started: 1, waiting: 1, blocked: 1, questions: 3 });
  });

  test("a close that drops the Questions and a Remove are batchSettings docs; a plain change writes neither field", () => {
    expect(inboxBatchSettings("b2", { close: true, dropQuestions: true }, 0)).toMatchObject({ kind: "batchSettings", batch: "b2", close: true, dropQuestions: true });
    expect(inboxBatchSettings("b1", { remove: true }, 0)).toMatchObject({ kind: "batchSettings", batch: "b1", close: false, remove: true });
    const plain = inboxBatchSettings("b2", { newItems: "start" }, 0);
    expect("dropQuestions" in plain || "remove" in plain || "agentsAtOnce" in plain).toBe(false);
  });

  test("a closed batch is listed last with its word and its Items, so it can be removed; a Remove on its way says so", () => {
    const items = [{ batch: "b1", class: "done" as const }, { batch: "b1", class: "todo" as const }, ...ITEMS];
    const inbox = [doc("3-batchSettings-r", { kind: "batchSettings", batch: "b1", newItems: null, close: false, remove: true })];
    const entries = batchEntries({ workspace: WORKSPACE, items, batchViews: {}, reports: {}, inbox });
    expect(entries.at(-1)).toMatchObject({ id: "b1", label: "old · closed", word: "closed", count: 2, removing: true, report: null });
    expect(removeWords(entries.at(-1) as never)).toBe("Jarvis deletes old, its 2 Items, their Questions and its report. GitHub keeps every issue and PR as they are.");
  });
});

// Task 19b (design §5.13): the Reviews batch never ends; its report is its newest round's, and opens once per round.
describe("the Reviews batch's round", () => {
  const reviews = { batches: { b7: batch({ id: "b7", name: "Reviews", source: { type: "reviews" }, beganAt: 4 }) } };
  const round = (startedAt: string, ended: boolean) => ({ allDone: ended, items: 30, ended: 20, leftBlocked: 0, round: { startedAt, ended, count: 27, endedCount: ended ? 27 : 3 } });

  test("the Reviews report opens at the round's end", () => {
    const running = batchEntries({ workspace: reviews, items: [], batchViews: { b7: round("2026-12-01T09:00:00Z", false) }, reports: {}, inbox: [] });
    expect(running[0]).toMatchObject({ report: null });
    const first = batchEntries({ workspace: reviews, items: [], batchViews: { b7: round("2026-12-01T09:00:00Z", true) }, reports: { b7: {} as never }, inbox: [] });
    expect(first[0]).toMatchObject({ report: "shown", reportKey: "b7@2026-12-01T09:00:00Z" });
    expect(reportToOpen(first, new Set())).toBe("b7");
    expect(reportToOpen(first, new Set(["b7@2026-12-01T09:00:00Z"]))).toBeNull();
    // The next round's end opens its report again, once.
    const next = batchEntries({ workspace: reviews, items: [], batchViews: { b7: round("2026-12-02T09:00:00Z", true) }, reports: { b7: {} as never }, inbox: [] });
    expect(reportToOpen(next, new Set(["b7@2026-12-01T09:00:00Z"]))).toBe("b7");
  });

  // Review fix I3: a report left open while the next round starts is not kept as that round's, so its end still opens it.
  test("a report open across a round's start still opens at that round's end", () => {
    const running = batchEntries({ workspace: reviews, items: [], batchViews: { b7: round("2026-12-02T09:00:00Z", false) }, reports: { b7: {} as never }, inbox: [] });
    expect(keptAsOpened(running[0]!)).toBeNull();
    const shown = new Set(["b7@2026-12-01T09:00:00Z"]);
    const ended = batchEntries({ workspace: reviews, items: [], batchViews: { b7: round("2026-12-02T09:00:00Z", true) }, reports: { b7: {} as never }, inbox: [] });
    expect(reportToOpen(ended, shown)).toBe("b7");
    expect(keptAsOpened(ended[0]!)).toBe("b7@2026-12-02T09:00:00Z");
  });

  test("any other batch's report is kept as opened by its id, as before", () => {
    const entries = batchEntries({ workspace: WORKSPACE, items: ITEMS, batchViews: { run: { allDone: true, items: 1, ended: 1, leftBlocked: 0 } }, reports: { b3: {} as never, run: {} as never }, inbox: [] });
    expect(entries.filter((entry) => entry.word !== "closed").map(keptAsOpened)).toEqual(["b3", "b2", "run"]);
  });
});
