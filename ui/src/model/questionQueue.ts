/*
 * The focus queue and the batch filter of the Questions (issue #13). A large batch asks many rating Questions: the
 * column shows them one at a time, in dispatch order, with their count ("QUESTION 1 of 87 · 39 Items"), and the
 * user may skip a card to the end of the queue. The batch chip over the hive filters the Questions as it filters
 * the hive: the column, "Open questions on", Needs you and the reactor show only the shown chip's Items. Pure: no
 * React, no transport.
 */
import type { BatchId } from "../protocol/generated/BatchId";
import type { Item } from "../protocol/generated/Item";
import type { ItemId } from "../protocol/generated/ItemId";
import type { QuestionId } from "../protocol/generated/QuestionId";
import { ALL, type ChipValue } from "./batches";
import { isSessionChoice } from "./brainstorm";
import { laneCardBatch } from "./laneCard";
import { isRateCard, isStartCard, startCardBatch } from "./startCard";
import { type StoredQuestion, awaitsAnswer } from "./types";

/** What the queue reads of a Question. */
type Queued = Pick<StoredQuestion, "id" | "kind" | "item" | "status" | "askedAt"> & { evidence?: unknown };

/** What the queue reads of an Item: its id and whether it started (its Worker). */
type QueueItem = { id: ItemId; worker: Item["worker"] | { state: string } | null | undefined };

/**
 * Whether `question` is a rating Question of the queue: an open `choice` `<item>-<k>` (a rating's id) about an Item of
 * `notStarted`, one that has not started (no Worker), as the engine counts them (`rating_pace`); a Brainstorm session's
 * card is not one, nor a card of its own id (a MERGE?, a ceiling, a failure or an end card).
 */
function isRatingQuestion(question: Queued, notStarted: ReadonlySet<ItemId>): boolean {
  const { item } = question;
  return (
    question.kind === "choice" &&
    item !== null &&
    notStarted.has(item) &&
    question.id.startsWith(`${item}-`) &&
    /^\d+$/.test(question.id.slice(item.length + 1)) &&
    awaitsAnswer(question) &&
    !isSessionChoice(question)
  );
}

/** Whether `question` is an open Review card (the Review desk, board R.5): the desk answers them one at a time too. */
function isOpenReview(question: Queued): boolean {
  return question.kind === "review" && awaitsAnswer(question);
}

/**
 * The focus queue: the open rating Questions and Review cards, in dispatch order (their Items' order in `items`, the
 * engine's), each Item's as asked; a card the user skipped goes to the end, in the order skipped.
 */
export function focusQueue<Q extends Queued>(questions: readonly Q[], items: readonly QueueItem[], skipped: readonly QuestionId[]): Q[] {
  const place = new Map(items.map((item, index) => [item.id, index]));
  const notStarted = new Set(items.filter((item) => !item.worker).map((item) => item.id));
  const skippedAt = new Map(skipped.map((id, index) => [id, index]));
  const rank = (question: Q): [number, number, number] => [
    skippedAt.has(question.id) ? 1 : 0,
    skippedAt.get(question.id) ?? place.get(question.item as ItemId) ?? 0,
    Date.parse(question.askedAt) || 0,
  ];
  return questions
    .filter((question) => isRatingQuestion(question, notStarted) || isOpenReview(question))
    .toSorted((left, right) => {
      const [a, b] = [rank(left), rank(right)];
      return a[0] - b[0] || a[1] - b[1] || a[2] - b[2] || left.id.localeCompare(right.id);
    });
}

/** How many Items the queue's cards are about: "39 Items". */
export function queueItems(queue: readonly Pick<Queued, "item">[]): number {
  return new Set(queue.map((question) => question.item)).size;
}

/** The one rating card the column shows: the selected Item's first in the queue, else the queue's head; null: none. */
export function focusOf<Q extends Pick<Queued, "item">>(queue: readonly Q[], selectedItemId: ItemId | null): Q | null {
  return queue.find((question) => question.item !== null && question.item === selectedItemId) ?? queue[0] ?? null;
}

/**
 * The Questions under the shown chip: All shows every one; another chip shows the Questions of its Items (`cells`,
 * the hive's cells under it), a batch's own start and rate cards when the chip is that batch, and the cards of no
 * Item and no batch (a setup card, a request's "Which repository?"). A Question of an Item on the board under
 * another chip, or of another batch, is left out. A Review card shows only under the Reviews chip (`reviews`, the open
 * Reviews batch), never under All: the desk is where the user reviews, one card at a time (board R.5). A review item's
 * other cards (`reviewItems`: a MERGE?, a setup card) show under All and the Reviews chip, never under another batch's:
 * a review item has no cell, so the desk takes them over (Task 14). APPROVE n's confirm card (`<batch>-approve-<k>`,
 * board R.7) shows only under its batch's chip, as a Review card does.
 */
export function questionsUnderChip<Q extends Pick<Queued, "id" | "kind" | "item"> & { batch?: BatchId | null }>(
  questions: readonly Q[],
  {
    shown,
    cells,
    board,
    reviews = null,
    reviewItems = NO_ITEMS,
  }: { shown: ChipValue; cells: ReadonlySet<ItemId>; board: ReadonlySet<ItemId>; reviews?: BatchId | null; reviewItems?: ReadonlySet<ItemId> },
): Q[] {
  const ofDesk = (question: Q) => onlyOnTheDesk(question);
  const others = questions.filter((question) => !ofDesk(question));
  if (shown === ALL) {
    return others;
  }
  const ofReviewItem = (question: Q) => question.item !== null && reviewItems.has(question.item);
  if (shown === reviews) {
    return questions.filter((question) => (ofDesk(question) ? question.kind === "review" || laneCardBatch(question) === reviews : ofReviewItem(question) || underBatch(question, { shown, cells, board })));
  }
  return others.filter((question) => !ofReviewItem(question) && underBatch(question, { shown, cells, board }));
}

const NO_ITEMS: ReadonlySet<ItemId> = new Set();

/**
 * Whether `question` shows only under the Reviews chip: a Review card, or APPROVE n's confirm card (board R.7), which
 * belongs to the desk as a Review card does. A click on its notification switches to that chip first.
 */
export function onlyOnTheDesk(question: Pick<Queued, "id" | "kind" | "item">): boolean {
  return question.kind === "review" || laneCardBatch(question) !== null;
}

/** Whether a Question that is no Review card shows under a batch's chip. */
function underBatch<Q extends Pick<Queued, "id" | "kind" | "item"> & { batch?: BatchId | null }>(
  question: Q,
  { shown, cells, board }: { shown: ChipValue; cells: ReadonlySet<ItemId>; board: ReadonlySet<ItemId> },
): boolean {
  if (question.item !== null && board.has(question.item)) {
    return cells.has(question.item);
  }
  const batch = isStartCard(question) || isRateCard(question) ? startCardBatch(question) : null;
  return batch === null || batch === shown;
}
