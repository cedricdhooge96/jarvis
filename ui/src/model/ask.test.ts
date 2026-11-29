import { describe, expect, test } from "vitest";
import type { ItemId } from "../protocol/generated/ItemId";
import { ASK_WORDS, askKind, asksByItem, firstAsk, type AskKind, type ItemAskKind } from "./ask";
import { isStartCard } from "./startCard";

const TEST = { id: "QA1", criterion: "", role: "", title: "The login loops back", steps: [], expected: "", result: null };

const MERGE = { pr: 120, title: "Format the order dates", checks: 12, approvedBy: ["reviewer-a"], changedFiles: 5, additions: 182, deletions: 12, method: "squash" };

describe("askKind", () => {
  test.each<[string, Parameters<typeof askKind>[0], AskKind]>([
    ["a permission prompt is permission", { id: "acme-demo-15-1", kind: "permission" }, "permission"],
    ["a qa plan with a test is qa", { id: "acme-demo-105-1", kind: "qa", question: "Test the fix", tests: [TEST] }, "qa"],
    // The doubt confirm of before protocol 8 is gone: the engine asks a plan card instead (user-flow P2 Task 11).
    ["the old doubt confirm is a question", { id: "acme-demo-102-plan-1", kind: "confirm", question: "Start #102 with this plan?" }, "question"],
    ["a choice that carries merge is merge", { id: "merge-acme-demo-206-a1b2c3d4e5f6", kind: "choice", question: "Merge #120?", merge: MERGE }, "merge"],
    ["the gate is start", { id: "run-1", kind: "confirm", question: "Start the batch?" }, "start"],
    ["a Worker's choice is a question", { id: "acme-demo-104-1", kind: "choice", question: "Which date format?" }, "question"],
    ["a confirm is a question", { id: "acme-demo-104-2", kind: "confirm", question: "Keep the old export?" }, "question"],
    ["a text is a question", { id: "acme-demo-104-3", kind: "text", question: "Which branch?" }, "question"],
    ["a plan question is plan", { id: "acme-demo-104-plan-1", kind: "plan" }, "plan"],
    // User-flow P4 (boards 5.6, 5.7): the end of a Research flow and of a Brainstorm flow, each its own word.
    ["a Research Item's report is report", { id: "acme-demo-15-report-1", kind: "report", question: "Why does the export time out?" }, "report"],
    ["a Brainstorm Item's design is design", { id: "acme-demo-21-design-1", kind: "design" }, "design"],
  ])("%s", (_case, question, kind) => {
    expect(askKind(question)).toBe(kind);
  });

  test("a qa plan with no usable test is a question", () => {
    expect(askKind({ id: "acme-demo-105-1", kind: "qa", question: "Test the fix", tests: [] })).toBe("question");
    expect(askKind({ id: "acme-demo-105-1", kind: "qa", question: "Test the fix", tests: [{ id: "", title: "no id" }] })).toBe("question");
    expect(askKind({ id: "acme-demo-105-1", kind: "qa", question: "Test the fix" })).toBe("question");
  });

  test("a merge choice without the facts is a question", () => {
    expect(askKind({ id: "merge-acme-demo-21-a1b2c3d4e5f6", kind: "choice", question: "Merge #21?" })).toBe("question");
  });

  test("the repository's flow file card is a gold QUESTION, the repository's: it marks no Item (board 3.8, P4 Task 15)", () => {
    const file = { id: "flow-file-acme--demo-1", kind: "flowFile", item: null, repo: "acme/demo", blob: "3f9a", changes: [], newCommands: [], first: true, askedAt: "2026-11-22T09:30:00.000Z" };
    expect(askKind(file)).toBe("question");
    expect(ASK_WORDS[askKind(file)]).toBe("QUESTION");
    expect(asksByItem([file]).size).toBe(0);
  });

  test("REPORT and DESIGN are words of Needs you, and mark their Item (boards 5.6, 5.7)", () => {
    expect([ASK_WORDS.report, ASK_WORDS.design]).toEqual(["REPORT", "DESIGN"]);
    const asks = asksByItem([
      { id: "acme-demo-15-report-1", kind: "report", item: "acme-demo-15" },
      { id: "acme-demo-21-design-1", kind: "design", item: "acme-demo-21" },
    ]);
    expect([...asks]).toEqual([
      ["acme-demo-15", ["report"]],
      ["acme-demo-21", ["design"]],
    ]);
  });

  test("a clean-up choice is a question", () => {
    const cleanUpCard = { id: "clean-up-acme-demo-108", kind: "choice" as const, question: "Remove gh-108's worktree?", cleanUp: { worktree: "/repos/demo/.claude/worktrees/gh-108", files: [] } };
    expect(askKind(cleanUpCard)).toBe("question");
  });

  // Before protocol 6 the engine asked to merge with a confirm or a choice that carried no facts.
  test("the old merge asks are questions", () => {
    expect(askKind({ id: "merge-acme-demo-21", kind: "confirm", question: "Merge #21?" })).toBe("question");
    expect(askKind({ id: "merge-acme-demo-21-a1b2c3d4e5f6", kind: "choice", question: "Merge #21 now?" })).toBe("question");
  });

  test("a request's which repository? choice is a question, not the gate", () => {
    expect(askKind({ id: "run-3", kind: "choice", question: "Which repository?" })).toBe("question");
  });
});

describe("isStartCard", () => {
  // The engine's `gate::is_gate`: a `confirm` whose id is `<batch id>-<k>`, the batch id `run` (the batch a store of
  // schema 7 held) or `b<k>` (a new one).
  test("a_batch_start_card_is_a_gate", () => {
    for (const id of ["b2-1", "b12-3", "run-3"]) {
      expect(isStartCard({ id, kind: "confirm" }), id).toBe(true);
    }
  });

  test("no_other_question_is_a_gate", () => {
    for (const [id, kind] of [
      ["run-3", "choice"],
      ["acme-demo-15-1", "confirm"],
      ["b-1", "confirm"],
      ["bx-1", "confirm"],
      ["b2-", "confirm"],
      ["b2-1a", "confirm"],
      ["loose-1", "confirm"],
    ] as const) {
      expect(isStartCard({ id, kind }), `${id} ${kind}`).toBe(false);
    }
  });

  test("a_new_batch_start_card_marks_its_items_start", () => {
    const asks = asksByItem([{ id: "b2-1", kind: "confirm", question: "Start these Items?", items: ["acme-demo-102" as ItemId] }]);
    expect(asks.get("acme-demo-102" as ItemId)).toEqual(["start"]);
    expect(askKind({ id: "b2-1", kind: "confirm" })).toBe("start");
  });

  test("a start Question is START? and marks its rows' Items, but a row in another batch; the rate card is START? too", () => {
    const rows = [
      { item: "acme-demo-102" as ItemId, inBatch: null },
      { item: "acme-demo-110" as ItemId, inBatch: "iteration 12" },
    ];
    const asks = asksByItem([
      { id: "b2-1", kind: "start", item: null, rows },
      { id: "acme-demo-24-start-1", kind: "start", item: "acme-demo-24", rows: [{ item: "acme-demo-24" as ItemId, inBatch: null }] },
    ]);
    expect([...asks]).toEqual([
      ["acme-demo-102", ["start"]],
      ["acme-demo-24", ["start"]],
    ]);
    expect(askKind({ id: "b2-1", kind: "start" })).toBe("start");
    expect(askKind({ id: "b4-rate-1", kind: "confirm", question: "Rate these 24 Items?" })).toBe("start");
  });
});

describe("firstAsk", () => {
  test("firstAsk orders permission, question, plan, design, report, qa, merge, start", () => {
    const order: ItemAskKind[] = ["permission", "question", "plan", "design", "report", "qa", "merge", "start"];
    for (const [index, kind] of order.entries()) {
      // Every ask less urgent than `kind`, in reverse, with `kind` last: `kind` still wins.
      const lessUrgent = order.slice(index + 1).toReversed();
      expect(firstAsk([...lessUrgent, kind]), kind).toBe(kind);
    }
  });

  test("no ask gives null", () => {
    expect(firstAsk([])).toBeNull();
  });
});
