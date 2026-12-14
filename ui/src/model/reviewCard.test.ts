import { describe, expect, test } from "vitest";
import type { Item } from "../protocol/generated/Item";
import type { Question } from "../protocol/generated/Question";
import type { QuestionId } from "../protocol/generated/QuestionId";
import { reviewCard, reviewText, type ReviewQuestion } from "./reviewCard";

const HEAD = "4f1c2a9b7e3d4f1c2a9b7e3d4f1c2a9b7e3d4f1c";

type Review = Extract<Question, { kind: "review" }>;

/** Board R.5's card of api #482: a Dependabot bump whose checks fail, the read proposing Take over. */
const question = (more: Partial<Review> = {}): ReviewQuestion => ({
  id: "review-acme-api-482-4f1c2a9b7e3d" as QuestionId,
  kind: "review",
  item: "acme-api-482",
  repo: "acme/api",
  head: HEAD,
  author: "dependabot[bot]",
  size: { files: 6, additions: 41, deletions: 12 },
  checks: { pass: 10, fail: 2, pending: 0, skipping: 0, cancel: 0 },
  read: {
    head: HEAD,
    summary: "A minor bump. Two tests fail because 3.5 removes a deprecated mapper option.",
    risk: "medium",
    proposed: "approve",
    draft: "Please fix the two failing tests.",
    at: "2026-10-30T09:50:00.000Z",
  },
  answers: ["approve", "requestChanges", "comment", "takeOver"],
  proposed: "takeOver",
  askedAt: "2026-10-30T09:55:00.000Z",
  ...more,
});

const item: Pick<Item, "repo" | "n" | "title"> = { repo: "acme/api", n: 482, title: "Bump spring-boot from 3.4 to 3.5" };

const at = { position: 2, total: 20 };

describe("reviewCard (board R.5)", () => {
  test("the proposed answer is primary", () => {
    const card = reviewCard(question(), item, at);
    expect(card.answers.map((each) => [each.label, each.primary])).toEqual([
      ["Approve", false],
      ["Request changes", false],
      ["Comment", false],
      ["Take over", true],
    ]);
    expect(card.head).toBe("REVIEW? 2 of 20 · PR #482");
    expect(card.repo).toBe("api");
    expect(card.title).toBe("Bump spring-boot from 3.4 to 3.5");
    expect(card.facts).toEqual({ line: "dependabot · +41 −12", files: "6 files", checks: "2 checks fail", checksFail: true });
    expect(card.risk).toBe("Risk medium");
    expect(card.proposal).toBe("Proposed: take over");
    expect(card.summary).toBe("A minor bump. Two tests fail because 3.5 removes a deprecated mapper option.");
    expect(card.failure).toBeNull();
    // The phone shows the proposed answer first, then the rest in the engine's order.
    expect(card.byProposal.map((each) => each.answer)).toEqual(["takeOver", "approve", "requestChanges", "comment"]);
  });

  test("a failed read has no primary answer", () => {
    const failed = question({
      read: { head: HEAD, summary: "", risk: "medium", error: "the model call timed out", at: "2026-10-30T09:50:00.000Z" },
      answers: ["approve", "requestChanges", "comment"],
      proposed: null,
      checks: { pass: 8, fail: 0, pending: 0, skipping: 0, cancel: 0 },
    });
    const card = reviewCard(failed, item, at);
    expect(card.answers.some((each) => each.primary)).toBe(false);
    expect(card.failure).toBe("The read failed: the model call timed out.");
    expect(card.summary).toBeNull();
    expect(card.risk).toBe("Risk unknown");
    expect(card.proposal).toBe("No proposal");
    expect(card.facts.checks).toBe("checks green");
    expect(card.facts.checksFail).toBe(false);
  });

  test("a proposal the card does not offer is no primary answer", () => {
    const card = reviewCard(question({ answers: ["approve", "requestChanges", "comment"], proposed: "takeOver" }), item, at);
    expect(card.answers.some((each) => each.primary)).toBe(false);
  });

  test("take over shows only when the engine offers it", () => {
    expect(reviewCard(question(), item, at).answers.map((each) => each.answer)).toContain("takeOver");
    const teammate = question({ author: "teammate-a", answers: ["approve", "requestChanges", "comment"], proposed: "approve" });
    expect(reviewCard(teammate, item, at).answers.map((each) => each.label)).toEqual(["Approve", "Request changes", "Comment"]);
  });

  test("see the diff opens the PR's files", () => {
    const card = reviewCard(question(), item, at);
    expect(card.diffUrl).toBe("https://github.com/acme/api/pull/482/files");
    expect(card.prUrl).toBe("https://github.com/acme/api/pull/482");
  });

  test("a card whose Item has not come names no number and has no links", () => {
    const card = reviewCard(question(), undefined, at);
    expect(card.head).toBe("REVIEW? 2 of 20");
    expect(card.title).toBe("acme/api");
    expect(card.diffUrl).toBeNull();
    expect(card.prUrl).toBeNull();
  });

  test("a lone card names no count", () => {
    expect(reviewCard(question(), item, { position: 1, total: 1 }).head).toBe("REVIEW? · PR #482");
  });

  test("request changes and comment open the text field, approve and take over send at once", () => {
    expect(reviewCard(question(), item, at).answers.map((each) => [each.answer, each.opensText])).toEqual([
      ["approve", false],
      ["requestChanges", true],
      ["comment", true],
      ["takeOver", false],
    ]);
  });

  test("the checks that run, and none at all", () => {
    expect(reviewCard(question({ checks: { pass: 3, fail: 0, pending: 2, skipping: 0, cancel: 0 } }), item, at).facts.checks).toBe("checks running");
    expect(reviewCard(question({ checks: { pass: 0, fail: 1, pending: 0, skipping: 0, cancel: 0 } }), item, at).facts.checks).toBe("1 check fails");
    expect(reviewCard(question({ checks: { pass: 0, fail: 0, pending: 0, skipping: 0, cancel: 0 } }), item, at).facts.checks).toBe("no checks");
  });
});

describe("reviewText: what the text field starts from", () => {
  test("the read's draft", () => {
    expect(reviewText(question(), "requestChanges")).toBe("Please fix the two failing tests.");
  });

  test("a send that was not sent wins for its own answer", () => {
    const unsent = question({ unsent: { event: "comment", body: "My own words.", threads: [] } });
    expect(reviewText(unsent, "comment")).toBe("My own words.");
    expect(reviewText(unsent, "requestChanges")).toBe("Please fix the two failing tests.");
  });

  test("no read gives an empty field", () => {
    expect(reviewText(question({ read: null }), "comment")).toBe("");
  });
});
