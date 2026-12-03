import { describe, expect, test } from "vitest";
import parity from "../../../fixtures/parity.json";
import planAnswerJson from "../../../fixtures/samples/inbox-plan-answer.json";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { PlanCard as WireCard } from "../protocol/generated/PlanCard";
import { ASK_WORDS, askKind } from "./ask";
import { fromStore } from "./fromStore";
import { inboxPlanAnswer } from "./inboxDocs";
import { defaultPicks, planFlowName, picksFor, planCard, planChoice, type PlanQuestion } from "./planCard";
import { questionCard } from "./questionCard";
import type { StoredItem, StoredQuestion } from "./types";

const { questions, items } = parity.hud as unknown as { questions: Record<string, StoredQuestion>; items: Record<string, StoredItem> };

const planOf = (id: string): PlanQuestion => ({ ...questions[id], id }) as PlanQuestion;
const DOUBT = planOf("acme-demo-102-plan-1");
const NO_REVIEW = planOf("acme-demo-122-plan-1");
const ITEM = items["acme-demo-102"];

/** The doubt card with its wire card changed. */
const withCard = (card: Partial<WireCard>): PlanQuestion => ({ ...DOUBT, card: { ...DOUBT.card, ...card } });

describe("the plan card (board 5.2)", () => {
  test("a_plan_question_is_a_violet_plan_card", () => {
    // Its own kind: PLAN, the violet of board 0.1; the old doubt confirm "Start #<n> with this plan?" is no plan card.
    expect(askKind(DOUBT)).toBe("plan");
    expect(ASK_WORDS.plan).toBe("PLAN");
    expect(questionCard(DOUBT).ask).toBe("plan");
    expect(askKind({ id: "acme-demo-102-plan-1", kind: "confirm", question: "Start #102 with this plan?" })).toBe("question");
    const card = planCard(DOUBT, ITEM);
    expect([card.head, card.facts, card.title]).toEqual(["PLAN · #102 · flow Feature", "5 files · risk low", "Add CSV export to the orders list"]);
  });

  test("the_six_fields_show_as_board_5_2", () => {
    const card = planCard(DOUBT, ITEM);

    // Outcome and Approach are a sentence each; the other three are lists; You decide follows them.
    expect(card.fields.map((field) => [field.label, field.body.kind])).toEqual([
      ["Outcome", "text"],
      ["Approach", "text"],
      ["Changes", "list"],
      ["Not doing", "list"],
      ["Done when", "list"],
      ["You decide", "decide"],
    ]);
    expect(card.fields[0]?.body).toEqual({ kind: "text", text: "The user downloads the filtered orders as a CSV file." });
    expect(card.fields[2]?.body).toEqual({ kind: "list", lines: ["An export endpoint.", "A button on the orders page.", "A CSV formatter."] });
    expect(card.decide).toEqual([{ question: "A limit of 50,000 rows?", answers: [{ text: "Yes", isDefault: true }, { text: "No limit", isDefault: false }] }]);
  });

  test("a field the planner did not give says none (board 5.4's FAILS)", () => {
    const card = planCard(withCard({ outcome: "  ", changes: [], notDoing: [] }), ITEM);

    expect(card.fields.map((field) => field.body)).toEqual([
      { kind: "text", text: "none" },
      { kind: "text", text: "Add an Export button. Stream the rows from the orders query." },
      { kind: "text", text: "none" },
      { kind: "text", text: "none" },
      { kind: "list", lines: expect.any(Array) as string[] },
      { kind: "decide" },
    ]);
  });

  test("the_plan_card_shows_quick_fix_fields_done_when_first (boards 5.4, 5.5; D8)", () => {
    // Task 9: the engine sends the Item's flow's fields in their order and its word limit on the card.
    const card = planCard(withCard({ decide: [], outcome: "", approach: "", fields: ["doneWhen", "changes", "notDoing"], wordLimit: 57 }), ITEM, "Quick fix");

    // Board 5.5: checks first, then the change and what it leaves out.
    expect(card.head).toBe("PLAN · #102 · flow Quick fix");
    expect(card.fields.map((field) => field.label)).toEqual(["Done when", "Changes", "Not doing"]);
  });

  test("the card shows the engine's fields only, in the engine's order (Task 9: no field list of the HUD's own)", () => {
    const card = planCard(withCard({ decide: [], fields: ["doneWhen", "changes", "notDoing"], wordLimit: 57 }), ITEM, "Quick fix");
    expect(card.fields.map((field) => field.label)).toEqual(["Done when", "Changes", "Not doing"]);
  });

  test("the footer says the words, and the limit only when the plan is over it (Ruling R11)", () => {
    expect(planCard(DOUBT, ITEM).footer).toEqual({ words: "Reviewer: doubts, 1 point · 96 words", over: null });
    expect(planCard(withCard({ fields: ["doneWhen"], wordLimit: 57 }), ITEM, "Quick fix").footer).toEqual({ words: "Reviewer: doubts, 1 point · 96 words", over: "over the limit of about 57" });
  });

  test("an Item on a deleted user flow reads deleted flow (Task 16 M-5)", () => {
    expect(planFlowName(null, "f3")).toBe("deleted flow");
    expect(planFlowName(null, "feature")).toBe("Feature");
    expect(planFlowName({ name: "Docs only" }, "f1")).toBe("Docs only");
  });

  test("a flow that lists Risks and Steps shows them as card fields, not again in the detail; open points show even when You decide is not listed", () => {
    const card = planCard(withCard({ detail: { ...DOUBT.card.detail, risks: [["Large exports", "stream the rows"]], steps: [["1", "none"]] }, fields: ["outcome", "risks", "steps"] }), ITEM, "Mine");

    expect(card.fields.map((field) => [field.label, field.body.kind === "text" ? field.body.text : field.body.kind === "list" ? field.body.lines : field.body.kind])).toEqual([
      ["Outcome", "The user downloads the filtered orders as a CSV file."],
      ["Risks", ["Large exports: stream the rows"]],
      ["Steps", ["1: none"]],
      // The points the engine asked: their answer is the user's.
      ["You decide", "decide"],
    ]);
    expect(card.detail.map((section) => section.label)).not.toContain("Risks");
    expect(card.detail.map((section) => section.label)).not.toContain("Steps");
  });

  test("the head leaves out a size fact the plan did not give, and names one file as one", () => {
    expect(planCard(withCard({ files: null, risk: "medium" }), ITEM).facts).toBe("risk medium");
    expect(planCard(withCard({ files: 1, risk: null }), ITEM).facts).toBe("1 file");
    expect(planCard(withCard({ files: null, risk: null }), ITEM).facts).toBeNull();
    // With no Item at hand the head names the Item by its id.
    expect(planCard(DOUBT, undefined).head).toBe("PLAN · acme-demo-102 · flow Feature");
  });

  test("a_doubt_shows_the_gold_strip", () => {
    const card = planCard(DOUBT, ITEM);

    expect(card.strip).toEqual({
      look: "doubt",
      label: "Reviewer doubts · 1 point",
      lines: ["The plan never says which columns the CSV keeps. It also does not say what a list with 0 rows gives."],
    });
    expect(card.footer.words).toBe("Reviewer: doubts, 1 point · 96 words");
  });

  test("no_review_shows_its_reason", () => {
    const card = planCard(NO_REVIEW, undefined);

    // The decided drawing (parity judge L1): a sentence with a capital, then "You decide alone."
    // D1 (L2 B): the no-review strip has its own look, a dashed edge, and its label says what is missing.
    expect(card.strip).toEqual({ look: "missing", label: "No review · no second opinion", lines: ["The reviewer failed twice. You decide alone."] });
    expect(card.footer.words).toBe("Reviewer: none · 41 words");
  });

  test("no_review_keeps_the_engines_own_reason_as_a_sentence", () => {
    const why = (reason: string) => planCard({ ...NO_REVIEW, card: { ...NO_REVIEW.card, review: { kind: "noReview", reason } } }, undefined).strip?.lines;

    expect(why("claude exited 1: timed out")).toEqual(["Claude exited 1: timed out. You decide alone."]);
    expect(why("No reviewer answered.")).toEqual(["No reviewer answered. You decide alone."]);
  });

  test("an_empty_no_review_reason_reads_no_reason", () => {
    const why = (reason: string) => planCard({ ...NO_REVIEW, card: { ...NO_REVIEW.card, review: { kind: "noReview", reason } } }, undefined).strip?.lines;

    // D1: P2's gap, an empty reason read ". You decide alone."
    expect(why("")).toEqual(["The reviewer gave no reason. You decide alone."]);
    expect(why("  ")).toEqual(["The reviewer gave no reason. You decide alone."]);
  });

  test("an approve shows no strip and counts its minor points", () => {
    const approved = planCard(withCard({ review: { kind: "approve", minor: 1 } }), ITEM);
    expect([approved.strip, approved.footer.words]).toEqual([null, "Reviewer: approve, 1 minor point · 96 words"]);
    expect(planCard(withCard({ review: { kind: "approve", minor: 0 }, words: 1 }), ITEM).footer.words).toBe("Reviewer: approve · 1 word");
    expect(planCard(withCard({ review: { kind: "approve", minor: 3 } }), ITEM).footer.words).toBe("Reviewer: approve, 3 minor points · 96 words");
  });

  test("detail_unfolds_board_5_3: the sections in the board's order, each with its lines, none empty", () => {
    const card = planCard(DOUBT, ITEM);

    expect(card.detail.map((section) => [section.label, section.lines.length])).toEqual([
      ["Code map", 3],
      ["Steps", 5],
      ["Tests", 3],
      ["Always / never", 4],
      ["Risks", 1],
      ["Rejected", 1],
      ["Reviewer findings", 1],
    ]);
    expect(card.detail[0]?.lines[0]).toEqual(["orders/routes.ts", "The orders API. The new endpoint goes here."]);
    // A plan with no finding has no findings section; one with no detail at all has no "+ Detail".
    const none = { codeMap: [], steps: [], tests: [], alwaysNever: [], risks: [], rejected: [], claims: [], findings: [] };
    expect(planCard(NO_REVIEW, undefined).detail.map((section) => section.label)).not.toContain("Reviewer findings");
    expect(planCard(withCard({ detail: none }), ITEM).detail).toEqual([]);
  });
});

describe("the claims of a plan (issue #92)", () => {
  test("each claim the approach depends on shows with its mark, after the risks", () => {
    const claims: [string, string][] = [
      ["assumed", "The app exits without its secret (measure: `SECRET= npm start`)"],
      ["measured", "The config reads SECRET (`src/config.ts:3`)"],
    ];
    const card = planCard(withCard({ detail: { ...DOUBT.card.detail, claims } }), ITEM);
    const labels = card.detail.map((section) => section.label);

    expect(card.detail.find((section) => section.label === "Claims")?.lines).toEqual(claims);
    expect(labels.indexOf("Claims")).toBe(labels.indexOf("Risks") + 1);
  });
});

describe("what the user picks", () => {
  test("a_decide_chip_press_changes_the_pick: the picks start at each point's default and a press moves one", () => {
    expect(defaultPicks(NO_REVIEW.card)).toEqual([0, 0]);
    const defaults = { ...NO_REVIEW.card, decide: NO_REVIEW.card.decide.map((point, index) => ({ ...point, default: index + 1 })) };
    expect(defaultPicks(defaults)).toEqual([1, 2]);
    expect(planChoice(NO_REVIEW.card, [0, 0], 1, 2)).toEqual([0, 2]);
    // A pick outside the point's answers, or for a point the card has not, is no pick.
    expect(planChoice(NO_REVIEW.card, [0, 0], 1, 3)).toEqual([0, 0]);
    expect(planChoice(NO_REVIEW.card, [0, 0], 2, 0)).toEqual([0, 0]);
  });

  test("the picks that show are the user's when they fit the card, else the defaults", () => {
    expect(picksFor(NO_REVIEW.card, null)).toEqual([0, 0]);
    expect(picksFor(NO_REVIEW.card, [1, 2])).toEqual([1, 2]);
    // One point fewer, an answer past the last, a half pick: an earlier asking's, so no pick.
    expect(picksFor(NO_REVIEW.card, [1])).toEqual([0, 0]);
    expect(picksFor(NO_REVIEW.card, [0, 3])).toEqual([0, 0]);
    expect(picksFor(NO_REVIEW.card, [0, -1])).toEqual([0, 0]);
  });

  test("approve_sends_the_picks: the planAnswer doc of board 5.2", () => {
    const doc = inboxPlanAnswer(NO_REVIEW, { verdict: "approve", picks: [1, 2] }, Date.parse("2026-10-28T09:36:00Z"));

    expect(doc).toEqual({
      kind: "planAnswer",
      question: "acme-demo-122-plan-1",
      questionAskedAt: NO_REVIEW.askedAt,
      verdict: "approve",
      text: null,
      picks: [1, 2],
      at: "2026-10-28T09:36:00.000Z",
      doneAt: null,
      note: null,
    });
    // It has the fields of the engine's sample.
    expect(Object.keys(doc).toSorted()).toEqual(Object.keys(planAnswerJson).toSorted());
  });

  test("change_needs_text: a change without words, or with blank ones, is refused before it is written", () => {
    expect(() => inboxPlanAnswer(DOUBT, { verdict: "change", picks: [0], text: "  " })).toThrow("a change to a plan says what to change");
    expect(() => inboxPlanAnswer(DOUBT, { verdict: "change", picks: [0] })).toThrow("a change to a plan says what to change");
    expect(inboxPlanAnswer(DOUBT, { verdict: "change", picks: [0], text: " Put it beside the filter " }).text).toBe("Put it beside the filter");
    // A stop carries no text.
    expect(inboxPlanAnswer(DOUBT, { verdict: "stop", picks: [0], text: "ignored" }).text).toBeNull();
  });

  test("an approve carries the user's note, trimmed, and a blank note is none (issue #87)", () => {
    expect(inboxPlanAnswer(DOUBT, { verdict: "approve", picks: [0], text: " Cap the reports " }).text).toBe("Cap the reports");
    expect(inboxPlanAnswer(DOUBT, { verdict: "approve", picks: [0], text: "   " }).text).toBeNull();
  });

  test("a pick list that does not fit the card's points is refused", () => {
    expect(() => inboxPlanAnswer(NO_REVIEW, { verdict: "approve", picks: [0] })).toThrow(RangeError);
    expect(() => inboxPlanAnswer(NO_REVIEW, { verdict: "approve", picks: [0, 3] })).toThrow(RangeError);
    expect(() => inboxPlanAnswer({ ...DOUBT, kind: "choice" } as unknown as PlanQuestion, { verdict: "approve", picks: [0] })).toThrow(TypeError);
  });
});

describe("a planAnswer closes its plan question", () => {
  const entry = (extra: Partial<Extract<InboxEntry, { kind: "planAnswer" }>>): InboxEntry =>
    ({ ...planAnswerJson, id: "1-planAnswer-a", question: "acme-demo-102-plan-1", questionAskedAt: DOUBT.askedAt, ...extra }) as InboxEntry;
  const stored = (inbox: InboxEntry[]) => fromStore(parity.hud as never, inbox).questions.find((question) => question.id === "acme-demo-102-plan-1")!;

  test("open until it is answered, then answered with the words of its verdict and the picks", () => {
    expect(stored([]).status).toBe("open");
    expect(stored([entry({ verdict: "approve", picks: [1] })])).toMatchObject({ status: "answered", answer: "Approved", picks: [1] });
    expect(stored([entry({ verdict: "change", text: "Put it beside the filter" })])).toMatchObject({ status: "answered", answer: "Change: Put it beside the filter" });
    expect(stored([entry({ verdict: "stop" })])).toMatchObject({ status: "answered", answer: "Stopped" });
  });

  test("an answer to an earlier asking of the same id closes nothing", () => {
    expect(stored([entry({ questionAskedAt: "2026-10-27T09:00:00.000Z" })]).status).toBe("open");
  });

  test("a Run after says so (issue #94)", () => {
    expect(stored([entry({ verdict: "approve", picks: [0], runAfter: true })])).toMatchObject({ status: "answered", answer: "Approved, run after" });
  });
});

describe("two plans that change the same file (issue #94)", () => {
  const overlaps = [{ item: "acme-demo-16" as StoredItem["id"], name: "#16", title: "Sort the orders", files: ["orders/List.tsx", "lib/csv.ts"] }];

  test("an overlap names the other Item and each file, and offers Run after it", () => {
    const card = planCard(withCard({ overlaps }), ITEM);

    expect(card.overlap).toEqual({
      label: "Also changed by #16",
      lines: ["Also changed by #16: orders/List.tsx", "Also changed by #16: lib/csv.ts"],
      runAfter: "Run after #16",
    });
  });

  test("two Items are both named", () => {
    const two = [...overlaps, { item: "acme-demo-17" as StoredItem["id"], name: "#17", title: "Filter the orders", files: ["lib/csv.ts"] }];

    expect(planCard(withCard({ overlaps: two }), ITEM).overlap).toMatchObject({ label: "Also changed by #16 and #17", runAfter: "Run after #16 and #17" });
  });

  test("a card with no overlap offers no Run after", () => {
    expect(planCard(withCard({ overlaps: [] }), ITEM).overlap).toBeNull();
  });

  test("Run after is an Approve with runAfter; a plain Approve has none", () => {
    const question = withCard({ overlaps });
    expect(inboxPlanAnswer(question, { verdict: "approve", picks: [0], runAfter: true }, 1).runAfter).toBe(true);
    expect("runAfter" in inboxPlanAnswer(question, { verdict: "approve", picks: [0] }, 1)).toBe(false);
  });
});
