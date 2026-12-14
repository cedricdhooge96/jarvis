/*
 * The confirm card of APPROVE n (the Review desk, board R.7): the engine's `<batch>-approve-<k>` choice, whose `lane`
 * facts list every PR it approves, fixed at the ask, and say what a Confirm sends. Its answers are the engine's own
 * options, Back and `Confirm <n>`; it takes no free answer. Pure: no React, no transport.
 */
import type { BatchId } from "../protocol/generated/BatchId";
import type { LaneFacts } from "../protocol/generated/LaneFacts";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Question } from "../protocol/generated/Question";
import type { QuestionId } from "../protocol/generated/QuestionId";
import type { StoredQuestion } from "./types";

/** A lane card as the store holds it: a choice that carries its `lane` facts. */
export type LaneQuestion = Extract<Question, { kind: "choice" }> & { id: QuestionId; lane: LaneFacts } & Partial<Pick<StoredQuestion, "status" | "answer">>;

/** What tells a lane card from another Question. */
type LaneCardKey = { id: string; kind: string; item: string | null };

/** The engine's id of the card (`lane_approval::ask`): the batch, then `-approve-<k>`. */
const LANE_CARD = /^(run|b\d+)-approve-\d+$/;

/** The engine's word for Back (`lane_approval::BACK`). */
const BACK = "Back";

/**
 * Board R.7's line under the rows: what the engine does between the ask and the send (`lane_approval::confirm` and
 * `after_read`: a moved head drops a row with its line, the lane, checks too, is judged again at the read).
 */
export const LANE_FIXED_WORDS = "This set is fixed now. A PR whose head commit moves drops out, with a line that says so. At Confirm, Jarvis reads the checks again.";

/** Board R.7's foot: why the focus opens on Back. */
export const LANE_FOCUS_WORDS = "The focus opens on Back, so Enter twice never approves with no look.";

/** The batch of a lane card, by its id; null for any other Question. The card is a choice of no Item. */
export function laneCardBatch(question: LaneCardKey): BatchId | null {
  if (question.kind !== "choice" || question.item !== null) {
    return null;
  }
  return (LANE_CARD.exec(question.id)?.[1] as BatchId | undefined) ?? null;
}

/** Whether `question` is a lane card with its facts (an older engine's choice of the same id has none). */
export function isLaneCard<Q extends LaneCardKey>(question: Q): question is Q & LaneQuestion {
  return laneCardBatch(question) !== null && "lane" in question && typeof question.lane === "object" && question.lane !== null;
}

/** What the card draws. */
export type LaneCardView = {
  /** "Approve 7? · Reviews": the card's head, its batch's name at the end. */
  head: string;
  title: string;
  line: string;
  /** Each PR as "acme/web-app #415 Bump vite from 7.1 to 7.2", every one, in the ask's order. */
  rows: string[];
  back: string;
  /** The engine's own option, word for word: `Pick::of` refuses any other text. */
  confirm: string;
  /** "5 approved, 2 failed.", once every row of a confirmed card is decided; null before. */
  result: string | null;
};

export function laneCard(question: LaneQuestion, batchName: string): LaneCardView {
  const { rows, line, result } = question.lane;
  const count = rows.length;
  return {
    head: `Approve ${count}? · ${batchName}`,
    title: count === 1 ? "Approve this PR?" : `Approve these ${count} PRs?`,
    line,
    rows: rows.map((row) => `${row.repo} #${row.n} ${row.title}`),
    back: question.options.find((option) => option === BACK) ?? BACK,
    confirm: question.options.find((option) => option.startsWith("Confirm ")) ?? `Confirm ${count}`,
    result: result === undefined ? null : `${result}.`,
  };
}

/** The newest lane card of `batch`, by when it was asked; null with none. */
export function newestLaneCard<Q extends LaneCardKey & { askedAt?: string }>(questions: readonly Q[], batch: BatchId | null): Q | null {
  const cards = questions.filter((question) => batch !== null && laneCardBatch(question) === batch);
  return cards.toSorted((left, right) => (Date.parse(right.askedAt ?? "") || 0) - (Date.parse(left.askedAt ?? "") || 0))[0] ?? null;
}

/**
 * How the newest confirm of `batch` ended ("5 approved, 2 failed."), for the lane's line (board R.7's after-Confirm
 * desk); null while that card has no result, or with no card.
 */
export function laneResult<Q extends LaneCardKey & { askedAt?: string; lane?: LaneFacts }>(questions: readonly Q[], batch: BatchId | null): string | null {
  const result = newestLaneCard(questions, batch)?.lane?.result;
  return result === undefined ? null : `${result}.`;
}

/**
 * Whether the engine took a `batchSettings` doc of `batch` with `approveLane`, written at or after `since` (epoch ms), and
 * refused it with a note: that press asked no card ("a confirm card of the fast lane is open", no row waits), so a card
 * asked later is not its own.
 */
export function lanePressRefused(inbox: readonly InboxEntry[], batch: BatchId, since: number): boolean {
  return inbox.some((entry) => entry.kind === "batchSettings" && entry.batch === batch && entry.approveLane === true && entry.doneAt !== null && entry.note !== null && Date.parse(entry.at) >= since);
}
