import { describe, expect, test } from "vitest";
import parity from "../../../fixtures/parity.json";
import type { MergeFacts } from "../protocol/generated/MergeFacts";
import { mergeCard, type CheckRow } from "./mergeCard";
import type { StoredItem, StoredQuestion } from "./types";

const { questions, items } = parity.hud as unknown as { questions: Record<string, StoredQuestion>; items: Record<string, StoredItem> };

/** The parity fixture's MERGE? Question of Item `item` and that Item. */
function fromFixture(item: string) {
  const question = Object.entries(questions).find(([id, each]) => id.startsWith("merge-") && each.item === item);
  if (!question) {
    throw new Error(`no MERGE? card for ${item}`);
  }
  return { question: { ...question[1], id: question[0] } as StoredQuestion, item: items[item] };
}

/** A row as one line: its mark, label and value. */
const line = ({ mark, label, value }: CheckRow) => `${mark} ${label} ${value}`;

/** The #206 Question with other facts. */
function withFacts(facts: Partial<MergeFacts>) {
  const { question, item } = fromFixture("acme-demo-206");
  const merge = (question as Extract<StoredQuestion, { kind: "choice" }>).merge!;
  return { question: { ...question, merge: { ...merge, ...facts } } as StoredQuestion, item };
}

describe("the MERGE? card (board 6.1)", () => {
  test("board 6.1's first card", () => {
    const { question, item } = fromFixture("acme-demo-206");
    const card = mergeCard(question, item)!;

    expect([card.head, card.repo, card.title]).toEqual(["MERGE? · #206 · PR #120", "acme/demo", "Retry failed exports"]);
    expect(card.rows.map(line)).toEqual(["ok Conflicts none", "ok Checks 12 green", "ok Review approved by reviewer-a", "ok Manual QA passed in round 2"]);
    expect([card.size, card.note]).toEqual(["5 files · +182 −12 · squash", null]);
    expect([card.prUrl, card.diffUrl]).toEqual(["https://github.com/acme/demo/pull/120", "https://github.com/acme/demo/pull/120/files"]);
    // R2: the button reads Merge and sends the wire's option, `Merge now`.
    expect(card.answers).toEqual([
      { text: "Merge now", label: "Merge", recommended: true },
      { text: "Wait", label: "Wait", recommended: false },
    ]);
    // The plain MERGE? asks nothing more than its card says.
    expect(card.ask).toBeNull();
  });

  test("the variant with no reviewers", () => {
    const { question, item } = fromFixture("acme-api-31");
    const card = mergeCard(question, item)!;

    expect(card.head).toBe("MERGE? · #31 · PR #58");
    expect(card.rows.map(line)).toEqual(["ok Conflicts none", "ok Checks 8 green", "warn Review none required in this repository", "ok Manual QA passed"]);
    expect(card.note).toBe("You are the only check.");
  });

  test("no checks ran is a gold Checks row", () => {
    const { question, item } = fromFixture("acme-api-32");
    const card = mergeCard(question, item)!;

    // R3: no QA plan, no Manual QA row.
    expect(card.rows.map(line)).toEqual(["ok Conflicts none", "warn Checks No checks ran.", "warn Review none required in this repository"]);
  });

  test("one file and one check read in the singular", () => {
    const { question, item } = withFacts({ files: 1, checks: 1, additions: 6, deletions: 0, method: "rebase" });
    const card = mergeCard(question, item)!;

    expect(card.rows[1]).toEqual({ mark: "ok", label: "Checks", value: "1 green" });
    expect(card.size).toBe("1 file · +6 −0 · rebase");
  });

  test("an open or failed QA plan never shows a pass (Ruling 2-R22)", () => {
    const open = mergeCard(fromFixture("acme-demo-207").question, fromFixture("acme-demo-207").item)!;
    const failed = mergeCard(fromFixture("acme-demo-208").question, fromFixture("acme-demo-208").item)!;

    expect(open.rows.at(-1)).toEqual({ mark: "warn", label: "Manual QA", value: "waits for your QA (round 1)" });
    expect(failed.rows.at(-1)).toEqual({ mark: "bad", label: "Manual QA", value: "failed in round 2" });
  });

  test("a QA state the HUD does not know shows no Manual QA row", () => {
    const { question, item } = withFacts({ qa: { state: "skipped", round: 1 } as unknown as MergeFacts["qa"] });

    expect(mergeCard(question, item)!.rows.map(({ label }) => label)).toEqual(["Conflicts", "Checks", "Review"]);
  });

  test("the approvers read as a list; with no name, the merge is allowed by GitHub's rules, never a ✓", () => {
    const names = (approvedBy: string[], onlyCheck = false) => mergeCard(withFacts({ approvedBy, onlyCheck }).question, withFacts({}).item)!.rows[2];

    expect(names(["reviewer-a", "reviewer-b"])?.value).toBe("approved by reviewer-a and reviewer-b");
    expect(names(["reviewer-a", "reviewer-b", "reviewer-c"])?.value).toBe("approved by reviewer-a, reviewer-b and reviewer-c");
    // `missingApprovals: githubRules` at CLEAN with nobody approved (final review 3).
    expect(names([])).toEqual({ mark: "warn", label: "Review", value: "allowed by GitHub's rules" });
  });

  test("with no Item, the card is named by the Question and its head by the PR", () => {
    const { question } = fromFixture("acme-demo-206");
    const card = mergeCard({ ...question, item: null, repo: "acme/demo" } as StoredQuestion, undefined)!;

    expect([card.head, card.repo, card.title]).toEqual(["MERGE? · PR #120", "acme/demo", "Merge #120?"]);
  });

  test("a question without the block gives null", () => {
    const { question, item } = fromFixture("acme-demo-206");
    const plain = structuredClone(question) as Extract<StoredQuestion, { kind: "choice" }>;
    delete plain.merge;

    expect(mergeCard(plain, item)).toBeNull();
    expect(mergeCard(questions["acme-demo-104-1"] as StoredQuestion, items["acme-demo-104"])).toBeNull();
  });

  // Issue #134: the question about a merge shows in the merge card, whatever its words.
  test("a merge without an approval shows its question and its own options, Wait recommended", () => {
    const { question, item } = withFacts({ approvedBy: ["reviewer-a"] });
    const ask = {
      ...question,
      question: "Merge #120 without the approval of reviewer-b?",
      recommended: "Wait for their approval",
      options: ["Wait for their approval", "Merge now without them"],
    } as StoredQuestion;
    const card = mergeCard(ask, item)!;

    expect(card.ask).toBe("Merge #120 without the approval of reviewer-b?");
    expect(card.answers).toEqual([
      { text: "Wait for their approval", label: "Wait for their approval", recommended: true },
      { text: "Merge now without them", label: "Merge now without them", recommended: false },
    ]);
    expect(card.rows[2]).toEqual({ mark: "ok", label: "Review", value: "approved by reviewer-a" });
  });

  test("a PR that needs no review keeps its own question and a plain Merge now", () => {
    const { question, item } = withFacts({ approvedBy: ["reviewer-a"] });
    const ask = {
      ...question,
      question: "#120 needs no review here. Merge it with reviewer-a' approval?",
      recommended: "Wait for a review",
      options: ["Wait for a review", "Merge now"],
    } as StoredQuestion;
    const card = mergeCard(ask, item)!;

    expect(card.ask).toBe("#120 needs no review here. Merge it with reviewer-a' approval?");
    expect(card.answers.map(({ label }) => label)).toEqual(["Wait for a review", "Merge"]);
    expect(card.answers.map(({ text }) => text)).toEqual(["Wait for a review", "Merge now"]);
  });

  // Issue #134: a check that is red or missing, and a merge right after a conflict fix.
  test.each([
    ["Merge #120 with lint red?", ["Wait", "Merge now"], ["Wait", "Merge"], "Wait"],
    ["Merge #120 with a required check missing?", ["Wait", "Merge now"], ["Wait", "Merge"], "Wait"],
    ["Merge #120 after the conflict fix?", ["Merge now", "Wait"], ["Merge", "Wait"], "Merge now"],
  ])("%s shows in the merge card with its own answers", (words, options, labels, recommended) => {
    const { question, item } = withFacts({});
    const ask = { ...question, question: words, recommended, options } as StoredQuestion;
    const card = mergeCard(ask, item)!;

    expect(card.ask).toBe(words);
    expect(card.answers.map(({ text }) => text)).toEqual(options);
    expect(card.answers.map(({ label }) => label)).toEqual(labels);
    expect(card.answers.find(({ recommended: primary }) => primary)?.text).toBe(recommended);
  });
});
