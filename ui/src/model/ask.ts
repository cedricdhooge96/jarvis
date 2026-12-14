/*
 * The kind of an ask: what an open Question asks of the user, which its cell's word and its card both wear
 * (board 0.1, Rulings 2-R7 and 2-R16). The one rule for it; the start card, the plan card, a usable QA test and
 * the setup card (user-flow P1, Decision D1: a repository's, so it marks no cell) are read here, so the card
 * (`questionCard`) and the cell (`cell`) cannot drift.
 */
import type { ItemId } from "../protocol/generated/ItemId";
import { isRateCard, isStartCard } from "./startCard";

/**
 * What an ask asks: start a start card's Items (or rate a source's, the "Rate these N Items?" card), answer, review a PR
 * (the Review card, board R.5), allow, take a plan, run a QA plan, merge, or confirm how Jarvis
 * works in a repository (its setup card, board P1-A); read a Research Item's report (board 5.6) or approve a Brainstorm
 * Item's design (board 5.7), user-flow P4.
 */
export type AskKind = "start" | "question" | "review" | "permission" | "plan" | "report" | "design" | "qa" | "merge" | "setup";

/** The asks an Item's cell can wear: the setup card is a repository's, never an Item's (its Items are HELD · SETUP). */
export type ItemAskKind = Exclude<AskKind, "setup">;

/** Whether one test of a `qa` Question can be shown: it carries an id and a title. */
export function isUsableTest(test: unknown): test is { id: string; title: string } {
  if (typeof test !== "object" || test === null) {
    return false;
  }
  const { id, title } = test as { id?: unknown; title?: unknown };
  return typeof id === "string" && id !== "" && typeof title === "string";
}

/** What the kind of an ask reads of a Question: its id, kind and words, and the facts a kind may carry. */
export type AskedQuestion = { id: string; kind: string; question?: string; merge?: unknown; setup?: unknown; lane?: unknown; tests?: unknown };

/** Whether a `choice` carries the facts of `key` (protocol 6's merge, P1's setup): an object, not null. */
function carries(question: AskedQuestion, key: "merge" | "setup" | "lane"): boolean {
  return question.kind === "choice" && typeof question[key] === "object" && question[key] !== null;
}

/**
 * The kind of an open or closed Question: what its cell and its card wear. A `permission` prompt; a `qa` plan
 * with at least one usable test; a `plan` (the Plan card, board 5.2); a `report` (board 5.6) or a `design` (board 5.7),
 * the end of a Research or a Brainstorm flow (user-flow P4); a `choice` that carries the merge facts
 * (protocol 6) or the setup block (protocol 7); a start card or a rate card (`isStartCard`, `isRateCard`: gold START?); else a question. A merge ask from before
 * protocol 6 and a setup card from before protocol 7, which carry no facts, and the clean-up card are questions; so is
 * the repository's flow file card (`flowFile`, board 3.8, user-flow P4 Task 15): a gold QUESTION that names no Item.
 */
export function askKind(question: AskedQuestion): AskKind {
  if (question.kind === "permission") {
    return "permission";
  }
  if (question.kind === "qa") {
    return Array.isArray(question.tests) && question.tests.some(isUsableTest) ? "qa" : "question";
  }
  if (question.kind === "review") {
    return "review";
  }
  if (question.kind === "plan") {
    return "plan";
  }
  if (question.kind === "report") {
    return "report";
  }
  if (question.kind === "design") {
    return "design";
  }
  if (carries(question, "merge")) {
    return "merge";
  }
  if (carries(question, "setup")) {
    return "setup";
  }
  // APPROVE n's confirm card (board R.7) is gold as the Review card: the user decides on reviews.
  if (carries(question, "lane")) {
    return "review";
  }
  return isStartCard(question) || isRateCard(question) ? "start" : "question";
}

/** The word of an ask: its cell's word (board 0.1) and the first word of its card's head (board 0.2 c, R17). */
export type AskWord = "START?" | "QUESTION" | "REVIEW?" | "PERMISSION" | "PLAN" | "REPORT" | "DESIGN" | "QA" | "MERGE?" | "SETUP?";

/**
 * Each ask's word, the one source for the cell and the card head, so the two cannot drift. Each word is its own
 * type, so an Item's ask (`ItemAskKind`) reads a word its cell can show.
 */
export const ASK_WORDS = {
  start: "START?",
  question: "QUESTION",
  review: "REVIEW?",
  permission: "PERMISSION",
  plan: "PLAN",
  report: "REPORT",
  design: "DESIGN",
  qa: "QA",
  merge: "MERGE?",
  setup: "SETUP?",
} as const satisfies Record<AskKind, AskWord>;

/**
 * R7: the asks of an Item, the most urgent first. The setup card is a repository's and marks no Item's cell
 * (`ItemAskKind`), so it has no place here: an entry nothing read.
 */
const URGENCY: readonly ItemAskKind[] = ["permission", "question", "review", "plan", "design", "report", "qa", "merge", "start"];

/** R7: the most urgent of `asks`; null with none. */
export function firstAsk(asks: readonly ItemAskKind[]): ItemAskKind | null {
  return URGENCY.find((kind) => asks.includes(kind)) ?? null;
}

/**
 * Each Item's asks, from the Questions open now: the kind of each Question about an Item, and `start` for each Item an
 * open start card would start (a `start` Question's rows in no other batch; an old gate's `items`, none on an older
 * engine's gate, R21). A setup card names no Item; one that did would mark none.
 */
export function asksByItem(
  open: readonly (AskedQuestion & { item?: string | null; items?: readonly ItemId[]; rows?: readonly { item: ItemId; inBatch: string | null }[] })[],
): Map<ItemId, ItemAskKind[]> {
  const asks = new Map<ItemId, ItemAskKind[]>();
  const add = (id: ItemId, kind: ItemAskKind) => asks.set(id, [...(asks.get(id) ?? []), kind]);
  for (const question of open) {
    const kind = askKind(question);
    if (question.item && kind !== "setup") {
      add(question.item, kind);
    }
    if (isStartCard(question)) {
      const listed = question.kind === "start" ? (question.rows ?? []).filter((row) => row.inBatch === null).map((row) => row.item) : (question.items ?? []);
      for (const id of listed.filter((id) => id !== question.item)) {
        add(id, "start");
      }
    }
  }
  return asks;
}
