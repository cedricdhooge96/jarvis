import { describe, expect, test } from "vitest";
import type { Batch } from "../protocol/generated/Batch";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import { batchEntries, closeWords, refusedBatch, reportToOpen } from "./batchMenu";

const batch = (fields: Partial<Batch> & Pick<Batch, "id" | "name">): Batch => ({
  mark: "E40",
  source: { type: "epic", ref: "acme/demo#40" },
  iteration: null,
  state: "open",
  agentsAtOnce: 2,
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
    ]);
    expect(entries[1]).toMatchObject({ boardError: "the epic is gone", agentsAtOnce: 2, newItems: "ask", leaving: { running: 0, waiting: 2, blocked: 0 }, closing: false, note: null });
  });

  test("an untaken change shows at once; a taken change's note says why it was refused", () => {
    const inbox = [
      doc("1-batchSettings-a", { kind: "batchSettings", batch: "b2", agentsAtOnce: 1, newItems: null, close: false, doneAt: "2026-10-30T09:00:01Z", note: "no open batch has this id" }),
      doc("2-batchSettings-b", { kind: "batchSettings", batch: "b2", agentsAtOnce: 3, newItems: "start", close: true }),
    ];
    const [, epic] = batchEntries({ workspace: WORKSPACE, items: ITEMS, batchViews: {}, reports: {}, inbox });
    expect(epic).toMatchObject({ agentsAtOnce: 3, newItems: "start", closing: true, note: { id: "1-batchSettings-a", text: "no open batch has this id" } });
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

  test("close asks first while Items are not done, each group in its own words (Rulings R16, R12)", () => {
    expect(closeWords({ running: 0, waiting: 0, blocked: 0 })).toBeNull();
    expect(closeWords({ running: 1, waiting: 0, blocked: 0 })).toBe("1 Item goes on as loose work.");
    expect(closeWords({ running: 2, waiting: 3, blocked: 0 })).toBe("2 Items go on as loose work. 3 Items wait for your Yes.");
    expect(closeWords({ running: 0, waiting: 1, blocked: 2 })).toBe("1 Item waits for your Yes. 2 blocked Items stay blocked, as loose work.");
  });

  test("an entry counts its Items that leave on a close: running, not started, blocked", () => {
    const items = [
      { batch: "b2", class: "todo" as const, worker: { name: "gh-1", host: "This machine", state: "working" as const }, pr: null },
      { batch: "b2", class: "in-review" as const, worker: { name: "gh-2", host: "This machine", state: "done" as const }, pr: { number: 9, review: null, gates: ["ok", "ok", "ok", "na"] as never } },
      { batch: "b2", class: "todo" as const, worker: null, pr: null },
      { batch: "b2", class: "blocked" as const, worker: null, pr: null },
      { batch: "b2", class: "done" as const, worker: null, pr: null },
    ];
    const [epic] = batchEntries({ workspace: { batches: { b2: WORKSPACE.batches.b2 } }, items: items as never, batchViews: {}, reports: {}, inbox: [] });
    expect(epic?.leaving).toEqual({ running: 2, waiting: 1, blocked: 1 });
  });
});
