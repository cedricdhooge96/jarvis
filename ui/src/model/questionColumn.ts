/* The Questions in the column. */
import type { Item } from "../protocol/generated/Item";
import type { ItemId } from "../protocol/generated/ItemId";
import type { QuestionId } from "../protocol/generated/QuestionId";
import type { Batch } from "../protocol/generated/Batch";
import type { BatchId } from "../protocol/generated/BatchId";
import type { Timestamp } from "../protocol/generated/Timestamp";
import { isDisputeCard } from "./disputeCard";
import { isSessionChoice } from "./brainstorm";
import { isWorkersChoice } from "./workerChoice";
import { repoAndNumber } from "./items";
import { isQaCard, questionCard } from "./questionCard";
import { type QuestionStatus, type StoredQuestion, awaitsAnswer } from "./types";
import { clockTime } from "./time";
import { askKind, type AskKind, type AskedQuestion } from "./ask";
import { isRateCard, isStartCard, startCardBatch } from "./startCard";

/** The short name a question card shows: its item as repo-n, else its repo, else its id without the counter. */
export function questionSubject(
  doc: { id: QuestionId; repo?: string },
  item?: Pick<Item, "repo" | "n"> | null,
): string {
  if (item) {
    return repoAndNumber(item);
  }
  return doc.repo ? (doc.repo.split("/").at(-1) ?? "") : doc.id.replace(/-\d+$/, "");
}

/**
 * The head of a card that names its Item the board's way (boards 5.2 and 5.13): "<WORD> · #<n> · <owner/repo>"; with no
 * Item, the word and the short subject.
 */
export function itemHead(word: string, doc: { id: QuestionId; repo?: string }, item?: Pick<Item, "repo" | "n"> | null): string {
  return `${word} · ${item ? `#${item.n} · ${item.repo}` : questionSubject(doc)}`;
}

const CLOSED_STATUSES = new Set<QuestionStatus>(["answered", "dismissed"]);

function newestFirst<T>(timeOf: (value: T) => string | null | undefined) {
  return (left: T, right: T) => (Date.parse(timeOf(right) ?? "") || 0) - (Date.parse(timeOf(left) ?? "") || 0);
}

/**
 * The questions the column shows for the selection: those of the selected item, and those of no item on the
 * board (a batch's own, a request's "which repository?"). While an item is selected, those of no item show only
 * while open: the batch waits on them, but an answered one says nothing about the item. A batch's answered start or
 * rate card is the exception (Ruling B-T14e): its relay note says what Jarvis did with the answer, so it shows whatever
 * is selected while its own batch is in the workspace and it was asked at or after that batch's `beganAt`, as the
 * engine dates a start card (`answers.rs`, `asked_before_the_batch`); another batch, older or newer, moves nothing.
 * `elsewhere` lists the items whose open questions it leaves out, with their counts, in the order of `questions`.
 * The focus queue's one card (`focusId`, issue #13) shows whatever is selected.
 */
export function questionsFor<Q extends Pick<StoredQuestion, "id" | "kind" | "item" | "status" | "askedAt"> & { batch?: BatchId | null }>(
  questions: readonly Q[],
  {
    itemIds,
    selectedItemId,
    batches,
    focusId = null,
  }: { itemIds: ReadonlySet<ItemId>; selectedItemId: ItemId | null; batches: Readonly<Partial<Record<BatchId, Pick<Batch, "beganAt">>>>; focusId?: QuestionId | null },
): { shown: Q[]; elsewhere: { itemId: ItemId; count: number }[] } {
  const isItsBatchsCard = (question: Q) => {
    const batch = isStartCard(question) || isRateCard(question) ? startCardBatch(question) : null;
    const began = batch === null ? undefined : batches[batch]?.beganAt;
    return began !== undefined && Date.parse(question.askedAt) >= began;
  };
  const isShown = (question: Q) =>
    question.id === focusId ||
    question.item === selectedItemId ||
    ((!question.item || !itemIds.has(question.item)) && (!selectedItemId || awaitsAnswer(question) || isItsBatchsCard(question)));
  const elsewhere = new Map<ItemId, number>();
  for (const question of questions) {
    if (question.item !== null && awaitsAnswer(question) && !isShown(question)) {
      elsewhere.set(question.item, (elsewhere.get(question.item) ?? 0) + 1);
    }
  }
  return {
    shown: questions.filter(isShown),
    elsewhere: [...elsewhere].map(([itemId, count]) => ({ itemId, count })),
  };
}

/** The open and waiting questions as cards, permission prompts first, and the answered or dismissed ones as rows, each newest first. */
export function questionLists<Q extends Pick<StoredQuestion, "kind" | "status" | "askedAt" | "answeredAt" | "dismissedAt">>(
  questions: readonly Q[],
): { open: Q[]; closed: Q[] } {
  const permissionFirst = (question: Q) => (question.kind === "permission" ? 0 : 1);
  const newest = newestFirst<Q>((question) => question.askedAt);
  return {
    open: questions
      .filter(awaitsAnswer)
      .toSorted((left, right) => permissionFirst(left) - permissionFirst(right) || newest(left, right)),
    closed: questions
      .filter((question) => CLOSED_STATUSES.has(question.status))
      .toSorted(newestFirst<Q>((question) => question.answeredAt ?? question.dismissedAt ?? question.askedAt)),
  };
}

/** One row of a phone's Needs you list (board 7.6): an open card, its ask's kind, and the words its one line shows. */
export type NeedsYouRow = { id: QuestionId; item: ItemId | null; kind: AskKind; title: string };

/**
 * A phone's Needs you list (board 7.6): one row per open card of the workspace, whatever is selected, in the cards'
 * order (`questionLists`). A card about an Item on the board is titled "#<n> <title>"; any other by its question.
 */
export function needsYouRows<Q extends Pick<StoredQuestion, "id" | "kind" | "item" | "status" | "askedAt" | "answeredAt" | "dismissedAt"> & AskedQuestion>(
  questions: readonly Q[],
  items: ReadonlyMap<ItemId, Pick<Item, "repo" | "n" | "title">>,
): NeedsYouRow[] {
  return questionLists(questions).open.map((question) => {
    const item = question.item ? items.get(question.item) : undefined;
    return {
      id: question.id,
      item: question.item,
      kind: askKind(question),
      title: item ? `#${item.n} ${item.title}` : (question.question ?? questionSubject(question)),
    };
  });
}

/** The open Questions the card's "Question 2 of 3" counts: a permission prompt is no ask. */
export function openAsks<Q extends Pick<StoredQuestion, "kind">>(open: readonly Q[]): Q[] {
  return open.filter((question) => question.kind !== "permission");
}

/** Whether a Question offers "I need to clarify": only a choice about an Item parks it (issue #14), a request's "Which repository?" has none, nor a Brainstorm session's card, nor a Worker's choice (issue #62: its Other is the user's own words). */
export function canClarify(question: Pick<StoredQuestion, "status" | "kind" | "item"> & { evidence?: unknown; dispute?: unknown }): boolean {
  // A Brainstorm session's question and approaches cards take none: the engine refuses it (R17); nor does a dispute
  // card (issue #31): its free answer is the user's own ruling.
  return awaitsAnswer(question) && question.kind === "choice" && question.item !== null && !isSessionChoice(question) && !isDisputeCard(question) && !isWorkersChoice(question);
}

/** The word a closed question's row starts with: the user's decision on a permission prompt, else how it closed. */
function closedWord(doc: Pick<StoredQuestion, "status" | "decision">): string {
  if (doc.status === "dismissed") {
    return "Dismissed";
  }
  if (doc.decision) {
    return doc.decision === "allow" ? "Allowed" : "Denied";
  }
  return "Answered";
}

/**
 * Where a relayed reply stands with Jarvis: sent; or, when the Question was asked again (`refusedAnswers`), not
 * taken, when and why, whatever reply came after (a second device's, taken `superseded`).
 */
function relayLine(doc: Pick<StoredQuestion, "askedAgain">, relayedAt: Timestamp): string {
  return doc.askedAgain ? `Not taken ${clockTime(doc.askedAgain.at)}: ${doc.askedAgain.note}` : `Sent to Jarvis ${clockTime(relayedAt)}`;
}

/**
 * The one-line row of an answered or dismissed question; a decided permission prompt shows its command. Its
 * `kind` is the kind of the card it opens to (its `ask`), however it closed (answered, dismissed, or its
 * answer not taken): the user, after 3c, "an answered QA doesn't remain its styling and color", then "adapt this
 * for the other types". Only a QA plan's heading names its kind, as its card's head does beside a Question's.
 */
export function questionRow(
  doc: StoredQuestion,
  item?: Pick<Item, "repo" | "n"> | null,
): { heading: string; answer: string; relay: string | null; kind: AskKind } {
  const card = questionCard(doc);
  const isQa = isQaCard(card);
  // A QA plan's row names it as its card's head does: "QA", and a later round.
  const parts = [closedWord(doc), ...(isQa ? ["QA"] : []), questionSubject(doc, item), ...(isQa && card.round > 1 ? [`round ${card.round}`] : [])];
  const closedAt = doc.status === "dismissed" ? doc.dismissedAt : doc.answeredAt;
  if (closedAt) {
    parts.push(clockTime(closedAt));
  }
  return {
    kind: card.ask,
    heading: parts.join(" · "),
    // A QA card's answer is one line per test; the row reads them as one line.
    answer: ((doc.kind === "permission" ? doc.command : doc.answer) ?? "").split("\n").join(" · "),
    relay: doc.relayedAt ? relayLine(doc, doc.relayedAt) : null,
  };
}
