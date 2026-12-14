import type { EngineStatus } from "../protocol/generated/EngineStatus";
import type { ItemId } from "../protocol/generated/ItemId";
import type { QuestionId } from "../protocol/generated/QuestionId";
import type { SnapshotFrame } from "../protocol/generated/SnapshotFrame";
import { asksByItem } from "../model/ask";
import { cellFacts, cellState, flippedCells, type CellWord } from "../model/cell";
import { isOffline } from "../model/hud";
import { batchesDone, isPaused } from "../model/workspace";
import { openQuestions, parkedItems, relayingInFrame, unseenIds, type OpenQuestion } from "../model/question";
import { waitsOf } from "../model/held";
import { ratingInFlight, reviewOf, sessionOf, startInFlight } from "../model/starting";

/**
 * What changed between two views, as the HUD tells it: past-tense facts that drive the one-shot
 * motion (flip, enter, fold) and the spoken line. Produced by the store once per frame that
 * changes its view (a snapshot, or an engine status for `went-offline`), outside React, so
 * StrictMode's double effects never play a sound twice.
 */
export type TransitionEvent =
  | { kind: "cell-flipped"; itemId: ItemId; word: CellWord }
  | { kind: "card-entered"; questionId: QuestionId }
  | { kind: "card-folded"; questionId: QuestionId }
  | { kind: "questions-announced"; count: number }
  | { kind: "batch-done"; name: string }
  | { kind: "went-offline" };

/**
 * The events between `previous` and `next`:
 *
 * - a cell flips when an Item in both snapshots shows another word, and the event names the new one;
 * - a card folds when a Question open before is closed now (a removed Question does not fold);
 * - a card enters for a Question open now that `previous` did not hold at all;
 * - the new Questions are announced once, with their count;
 * - a batch that `previous` held in another state and `next` holds done is done (`batchesDone`).
 *
 * The first snapshot (`previous` null) gives no event, so a start or a reload is quiet.
 * `now` is part of the signature for time-bound rules; none of these depend on it yet.
 */
export function transitions(previous: SnapshotFrame | null, next: SnapshotFrame, now: number): TransitionEvent[] {
  void now;
  if (previous === null) {
    return [];
  }
  const openBefore = openQuestions(previous);
  const openNow = openQuestions(next);

  const flipped = flippedCells(cellWords(previous, openBefore), cellWords(next, openNow));
  const folded = [...openBefore.keys()].filter(
    (id) => !openNow.has(id) && Object.hasOwn(next.state.questions, id),
  );
  const entered = unseenIds(new Set(Object.keys(previous.state.questions)), openNow.keys());

  return [
    ...batchesDone(previous.state.workspace, next.state.workspace).map((name): TransitionEvent => ({ kind: "batch-done", name })),
    ...flipped.map(({ id, word }): TransitionEvent => ({ kind: "cell-flipped", itemId: id, word })),
    ...folded.map((questionId): TransitionEvent => ({ kind: "card-folded", questionId })),
    ...entered.map((questionId): TransitionEvent => ({ kind: "card-entered", questionId })),
    ...(entered.length > 0 ? [{ kind: "questions-announced", count: entered.length } as const] : []),
  ];
}

/** Each Item's cell word in `frame`, by the HUD's one cell rule (`cellState`) and the frame's own facts. */
function cellWords(frame: SnapshotFrame, open: Map<QuestionId, OpenQuestion>): Map<ItemId, CellWord> {
  const asked = [...open].flatMap(([id, { item }]) => {
    const question = frame.state.questions[id];
    return question ? [{ ...question, id, item }] : [];
  });
  const sources = { asks: asksByItem(asked), hosts: frame.hosts, parked: parkedItems(frame.state, frame.inbox), paused: isPaused(frame.state.workspace), relaying: relayingInFrame(frame) };
  const words = new Map<ItemId, CellWord>();
  for (const [id, item] of Object.entries(frame.state.items)) {
    const facts = cellFacts({ id, next: item.next ?? "", worker: item.worker, step: item.step, pr: item.pr, startInFlight: startInFlight(frame.itemViews, id), ratingInFlight: ratingInFlight(frame.itemViews, id), ...waitsOf(frame.itemViews, id), ...sessionOf(frame.itemViews, id), ...reviewOf(frame.itemViews, id) }, sources);
    words.set(id, cellState(item, facts).word);
  }
  return words;
}

/** What the offline rule reads of the store's view: the snapshot (its workspace) and the shell's engine status. */
export type OfflineWatch = { snapshot: SnapshotFrame | null; engine: Pick<EngineStatus, "state"> };

/**
 * Jarvis went offline: the view before held a snapshot and was not offline, and the view after holds
 * one and is (`isOffline`: the engine is down). It starts unknown: a workspace first seen offline (a
 * reload while the engine is down) is not news. The store checks it on every frame, as an engine
 * status frame changes it without a snapshot.
 */
export function wentOffline(before: OfflineWatch, after: OfflineWatch): TransitionEvent[] {
  if (!before.snapshot || !after.snapshot || isOffline(before.engine) || !isOffline(after.engine)) {
    return [];
  }
  return [{ kind: "went-offline" }];
}
