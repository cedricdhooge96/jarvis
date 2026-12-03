/*
 * The MERGE? card (board 6.1, user-flow spec §5.6): what it shows of the merge facts a `choice` carries since
 * protocol 6 (`MergeFacts`). Four rows (Conflicts, Checks, Review, Manual QA), the size of the change, the PR's links,
 * and the two answers. Rulings: 2-R2 (the button reads Merge, the wire keeps `Merge now`), 2-R3 (no Manual QA row
 * without a QA plan), 2-R22 (a ✓ never shows for an open or failed QA plan).
 */
import type { ItemNumber } from "../protocol/generated/ItemNumber";
import type { MergeFacts } from "../protocol/generated/MergeFacts";
import { ASK_WORDS, askKind } from "./ask";
import type { StoredItem, StoredQuestion } from "./types";

/** What a check row's mark says: passes, check this, runs, waits, off, fails. The view picks its sign and colour. */
export type CheckMark = "ok" | "warn" | "run" | "wait" | "off" | "bad";

/** One check row: its mark, its label ("Checks") and its value ("12 green"). */
export type CheckRow = { mark: CheckMark; label: string; value: string };

export type MergeCard = {
  /** "MERGE? · #206 · PR #120"; "MERGE? · PR #120" with no Item. */
  head: string;
  /** "acme/demo": the head's right side (R17). */
  repo: string;
  /** The Item's title; the Question's text with no Item. */
  title: string;
  rows: CheckRow[];
  /** "5 files · +182 −12 · squash". */
  size: string;
  /** "You are the only check." when nobody reviewed and none was required. */
  note: string | null;
  prUrl: string;
  /** The PR's files: `prUrl` + "/files". */
  diffUrl: string;
  /**
   * The question the card asks when it is not the plain "Merge #120?" (issue #134: a merge without an approval, a PR that
   * needs no review); null for the plain one, which its head already says.
   */
  ask: string | null;
  /** The card's answers, one button each, in the Question's order. */
  answers: MergeAnswer[];
};

/** One button of the card: the text it sends, the label it shows and whether the engine recommends it. */
export type MergeAnswer = { text: string; label: string; recommended: boolean };

/** The wire's option that merges at the head; its button reads `Merge` (R2). */
const MERGE_NOW = "Merge now";

/** "a", "a and b", "a, b and c". */
function listed(names: readonly string[]): string {
  return names.length <= 1 ? (names[0] ?? "") : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
}

/** `<n> <word>`, the word in the singular for one. */
export function counted(n: number, one: string, many: string): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** "#206" for an issue, "req-3" for a request-born Item. */
export function itemNumber(n: ItemNumber): string {
  return typeof n === "number" ? `#${n}` : n;
}

/**
 * The Review row: who approved; the user as the only check; else nobody approved and GitHub's rules let the merge
 * through (`missingApprovals: githubRules` at CLEAN): a check to make, never a ✓ without a name.
 */
function reviewRow(facts: MergeFacts): CheckRow {
  if (facts.approvedBy.length > 0) {
    return { mark: "ok", label: "Review", value: `approved by ${listed(facts.approvedBy)}` };
  }
  return facts.onlyCheck
    ? { mark: "warn", label: "Review", value: "none required in this repository" }
    : { mark: "warn", label: "Review", value: "allowed by GitHub's rules" };
}

/** The Manual QA row (Ruling 2-R22); none without a QA plan (R3). */
function qaRow(facts: MergeFacts): CheckRow[] {
  const qa = facts.qa;
  if (!qa) {
    return [];
  }
  switch (qa.state) {
    case "passed":
      return [{ mark: "ok", label: "Manual QA", value: qa.round > 1 ? `passed in round ${qa.round}` : "passed" }];
    case "open":
      return [{ mark: "warn", label: "Manual QA", value: `waits for your QA (round ${qa.round})` }];
    case "failed":
      return [{ mark: "bad", label: "Manual QA", value: `failed in round ${qa.round}` }];
    // A state from a newer engine: no row, rather than a word the HUD cannot vouch for.
    default:
      return [];
  }
}

/** The card's check rows, in board 6.1's order. */
function rowsOf(facts: MergeFacts): CheckRow[] {
  return [
    // The engine asks MERGE? only on a PR with no conflict.
    { mark: "ok", label: "Conflicts", value: "none" },
    facts.checks > 0 ? { mark: "ok", label: "Checks", value: `${facts.checks} green` } : { mark: "warn", label: "Checks", value: "No checks ran." },
    reviewRow(facts),
    ...qaRow(facts),
  ];
}

/** The card's answers: each option as a button, `Merge now` reading `Merge` (R2), any other option in its own words. */
function answersOf(question: Extract<StoredQuestion, { kind: "choice" }>): MergeAnswer[] {
  return question.options.map((text) => ({
    text,
    label: text === MERGE_NOW ? "Merge" : text,
    // A card with no recommendation (an older engine's) keeps its first answer primary, as the Merge button always was.
    recommended: text === (question.recommended ?? question.options[0]),
  }));
}

/**
 * Null for a Question with no `merge` block: it stays a plain card. A merge question carries the block whatever it asks
 * (issue #134), so "Merge #31 without the approval of X?" shows in this card, with its own options.
 */
export function mergeCard(question: StoredQuestion, item: StoredItem | undefined): MergeCard | null {
  // The same rule as the cell's word (`askKind`), so the card and the cell cannot drift.
  if (askKind(question) !== "merge" || question.kind !== "choice" || !question.merge) {
    return null;
  }
  const facts = question.merge;
  const subject = item ? `${itemNumber(item.n)} · ` : "";
  return {
    head: `${ASK_WORDS.merge} · ${subject}PR #${facts.pr}`,
    repo: item?.repo ?? question.repo ?? "",
    title: item?.title ?? question.question,
    rows: rowsOf(facts),
    size: `${counted(facts.files, "file", "files")} · +${facts.additions} −${facts.deletions} · ${facts.method}`,
    note: facts.onlyCheck ? "You are the only check." : null,
    prUrl: facts.url,
    diffUrl: `${facts.url}/files`,
    ask: question.question === `Merge #${facts.pr}?` ? null : question.question,
    answers: answersOf(question),
  };
}
