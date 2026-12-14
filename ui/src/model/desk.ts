/*
 * The desk (the Review desk, boards R.3 and R.4): what the Reviews chip draws in place of the hive. The review items
 * Start opened fall in three parts: FAST LANE (the facts put a row there), ONE AT A TIME (oldest first, a gold hold
 * reason), and AFTER YOUR ANSWER (each answered or taken-over row with its words). A row Start did not list waits on
 * the start card and is in no part. Pure: no React, no transport.
 */
import type { BatchId } from "../protocol/generated/BatchId";
import type { ChangeFacts } from "../protocol/generated/ChangeFacts";
import type { Item } from "../protocol/generated/Item";
import type { ItemId } from "../protocol/generated/ItemId";
import type { LaneFacts } from "../protocol/generated/LaneFacts";
import type { LaneHold } from "../protocol/generated/LaneHold";
import type { QuestionId } from "../protocol/generated/QuestionId";
import type { RequestedReview } from "../protocol/generated/RequestedReview";
import type { ReviewAnswer } from "../protocol/generated/ReviewAnswer";
import type { ReviewItemView } from "../protocol/generated/ReviewItemView";
import type { CellState, CellWord } from "./cell";
import { laneCardBatch, laneResult, newestLaneCard } from "./laneCard";
import { findingsWords, REVIEW_ANSWER_WORDS } from "./reviewCard";

/** What the desk reads of an Item: its place, its class, its batch, its review and the engine's view of it. */
export type DeskItem = Pick<Item, "repo" | "n" | "title" | "class" | "batch" | "requestedReview"> & { id: ItemId; review?: ReviewItemView };

/**
 * What the desk reads of a Question: an open Review card names its row's card and its proposal; APPROVE n's confirm
 * card (board R.7) its batch, when it was asked and its result.
 */
export type DeskQuestion = { id: QuestionId; kind: string; item: ItemId | null; status: string; proposed?: ReviewAnswer | null; askedAt?: string; lane?: LaneFacts };

/** How a row's word looks, by who acts (board R.0): you (review, merge), Jarvis (working), another (others), done (merged), nobody yet (idle), a problem (blocked). */
export type DeskLook = "review" | "merge" | "working" | "others" | "merged" | "idle" | "blocked";

/** A row's state words: the cell's word and second word, and their look. */
export type DeskWords = { word: CellWord; sub: string | null; look: DeskLook };

/** One row of the desk. */
export type DeskRow = {
  id: ItemId;
  title: string;
  /** "web-app #415": the repository's short name and the PR's number. */
  place: string;
  /**
   * The desktop's facts line: "dependabot · Bump, lock file only · checks green · read by rule", or the author and " · "
   * before a hold (a lane row whose approval failed too).
   */
  line: string;
  /** Why the row is not in the lane (the closed list), or why its lane approval failed (board R.7), in gold; null for none. */
  hold: string | null;
  /** The words after the hold: the proposal, "Jarvis reads it now.", a running deep review, a take over; null for none. */
  proposed: string | null;
  /** The phone's line under the title: the place, then the author and the change, a hold, or "taken over". */
  phoneLine: string;
  /** Whether the phone's line ends in the hold, in gold. */
  phoneHold: boolean;
  /** Its words; null on a lane row, which has none. */
  word: DeskWords | null;
  /** Its open Review card: a press on the row brings that card up; null with none. */
  question: QuestionId | null;
  /** It offers Skip: not once it merged, nor while a taken-over PR runs (board R.4's NO SKIP). */
  skip: boolean;
  /** It is in the fast lane: "Not in the lane" and Space take it out. */
  outOfLane: boolean;
};

/** The desk under the Reviews chip. */
export type DeskView = {
  /** "Reading 26 of 27" while reads run; null when none runs. */
  head: string | null;
  lane: DeskRow[];
  /** What APPROVE n counts: the lane rows that ask the user (not approved by themselves, no approval on its way). */
  approve: number;
  /** APPROVE n's confirm card while it is open (board R.7: the button shows pressed); null with none. */
  laneCard: QuestionId | null;
  /** How the newest confirm ended, "5 approved, 2 failed.", in the lane's line; null before it ended. */
  result: string | null;
  oneAtATime: DeskRow[];
  answered: DeskRow[];
};

/** Whether a card still takes the user's answer: open, or waiting for the user to clarify (`awaitsAnswer`). */
const awaits = (question: Pick<DeskQuestion, "status">) => question.status === "open" || question.status === "waiting";

/** The closed list of hold reasons (design §5.4) in the desk's words. */
const HOLD_WORDS: Record<LaneHold, string> = {
  notABumpOrDocsOrTests: "Not a bump and not docs or tests only",
  checksNotGreen: "Checks not green",
  majorBump: "Major-version bump",
  securityFix: "Security fix",
  overSizeCap: "Over the size cap",
  readSaysRisk: "The read says risk is not low",
  readFailed: "The read failed",
  takenOutByYou: "Taken out by you",
};

const BUMP_FILE_WORDS: Record<NonNullable<ChangeFacts["bumpFiles"]>, string> = {
  lock: "lock file only",
  manifest: "manifest only",
  manifestAndLock: "manifest and lock file",
};

const LOOKS: Partial<Record<CellWord, DeskLook>> = {
  "REVIEW?": "review",
  QUESTION: "review",
  PERMISSION: "review",
  PLAN: "review",
  QA: "review",
  "START?": "review",
  REPORT: "review",
  DESIGN: "review",
  "MERGE?": "merge",
  APPROVED: "merge",
  WORKING: "working",
  STARTING: "working",
  "PR · CI": "working",
  CONFLICT: "working",
  "CHANGES REQUESTED": "working",
  "WAITING FOR": "others",
  "ON OTHERS": "others",
  MERGED: "merged",
  BLOCKED: "blocked",
  "MACHINE DOWN": "blocked",
};

/** The order of the answered rows by their look (board R.4); a stable sort keeps them oldest first within one. */
const ANSWERED_ORDER: readonly DeskLook[] = ["working", "blocked", "others", "review", "merge", "idle", "merged"];

/** A cell state as a row's words: a row draws the cell's words in the look of who acts. */
export function deskWords(state: CellState): DeskWords {
  return { word: state.word, sub: state.sub, look: LOOKS[state.word] ?? "idle" };
}

/** The PR's author as the desk names it: a bot without its `[bot]`. */
function authorOf(requested: RequestedReview): string {
  return requested.author.replace(/\[bot\]$/, "");
}

/** What a change is, in the lane row's words: "Bump, lock file only", "Docs only, +2 −2", "Tests only, 3 files, +9 −9". */
function changeWords(changes: ChangeFacts | undefined): string | null {
  if (changes === undefined || changes.kind === "other") {
    return null;
  }
  if (changes.kind === "bump") {
    return ["Bump", ...(changes.devDependencies === true ? ["dev dependencies"] : []), ...(changes.bumpFiles ? [BUMP_FILE_WORDS[changes.bumpFiles]] : [])].join(", ");
  }
  const files = changes.files > 1 ? [`${changes.files} files`] : [];
  return [changes.kind === "docs" ? "Docs only" : "Tests only", ...files, `+${changes.additions} −${changes.deletions}`].join(", ");
}

/** The read's words on a lane row: "read by rule", else its first sentence ("read: fixes two dead links"). */
function readWords(read: RequestedReview["read"]): string | null {
  if (read === undefined || read.error !== undefined) {
    return null;
  }
  if (read.byRule === true) {
    return "read by rule";
  }
  const first = read.summary.split(/(?<=\.)\s/)[0]?.replace(/\.$/, "") ?? "";
  return first === "" ? null : `read: ${first.charAt(0).toLowerCase()}${first.slice(1)}`;
}

/**
 * The engine's reason is a fragment of a history line ("could not send the review: …"); the desk draws a row's reason
 * as a sentence, as it draws the hold words ("Checks not green."), so a failed row reads like a held one.
 */
function sentence(line: string): string {
  const capital = `${line.charAt(0).toUpperCase()}${line.slice(1)}`;
  return /[.!?]$/.test(capital) ? capital : `${capital}.`;
}

/** The part a row is in, or null for none: an ended row only after the user's answer, a merged one; a skip ends it unseen. */
function partOf(item: DeskItem, requested: RequestedReview): "lane" | "oneAtATime" | "answered" | null {
  const view = item.review;
  if (item.class === "skipped") {
    return null;
  }
  if (item.class === "done") {
    return requested.takenOver !== undefined || requested.verdict !== undefined ? "answered" : null;
  }
  if (requested.takenOver !== undefined) {
    return "answered";
  }
  if (view?.opened !== true) {
    return null;
  }
  if (view.lane?.inLane === true) {
    return "lane";
  }
  // The engine's round: a verdict of the head does not answer a new request round at that head.
  return view.answered === true ? "answered" : "oneAtATime";
}

/** The words after a one-at-a-time or answered row's hold: what it waits on now. */
function proposedWords(requested: RequestedReview, view: ReviewItemView | undefined, card: DeskQuestion | undefined): string | null {
  if (requested.takenOver !== undefined) {
    return "Taken over: the Worker fixes the checks on the bot's branch.";
  }
  if (requested.deep?.state === "running") {
    return "Deep review runs.";
  }
  const draft = requested.deep?.state === "ready" ? requested.deep.draft : undefined;
  if (draft !== undefined) {
    // Board R.6. A draft of before the count came has none: it says no number rather than count the threads alone.
    const found = draft.findings === undefined ? "" : `: ${findingsWords(draft.findings)}`;
    return `Deep review done${found}. The draft waits on the card.`;
  }
  if (view?.reading === true) {
    return "Jarvis reads it now.";
  }
  const proposed = card?.proposed ?? (requested.read?.error === undefined ? requested.read?.proposed : undefined);
  return proposed ? `Proposed: ${REVIEW_ANSWER_WORDS[proposed].toLowerCase()}` : null;
}

function rowOf(item: DeskItem, requested: RequestedReview, part: "lane" | "oneAtATime" | "answered", card: DeskQuestion | undefined, cell: CellState | undefined): DeskRow {
  const view = item.review;
  const author = authorOf(requested);
  const place = `${item.repo.split("/").at(-1)} #${item.n}`;
  const base = { id: item.id, title: item.title, place, question: card?.id ?? null, skip: item.class !== "done" && requested.takenOver === undefined };
  const failed = part === "lane" ? view?.lane?.failed : undefined;
  if (failed !== undefined) {
    // Board R.7's after-Confirm desk: a row whose approval failed stays in the lane and says why, in gold.
    const why = sentence(failed);
    return { ...base, line: `${author} · `, hold: why, proposed: null, phoneLine: [place, author, why].join(" · "), phoneHold: true, word: null, outOfLane: true };
  }
  if (part === "lane") {
    const change = changeWords(requested.changes);
    return {
      ...base,
      line: [author, change, "checks green", readWords(requested.read)].filter((each) => each !== null).join(" · "),
      hold: null,
      proposed: null,
      phoneLine: [place, author, change].filter((each) => each !== null).join(" · "),
      phoneHold: false,
      word: null,
      outOfLane: true,
    };
  }
  const reason = part === "oneAtATime" && view?.lane?.hold !== undefined ? HOLD_WORDS[view.lane.hold] : null;
  const proposed = part === "answered" && requested.takenOver === undefined ? null : proposedWords(requested, view, card);
  return {
    ...base,
    line: reason !== null || proposed !== null ? `${author} · ` : author,
    hold: reason === null ? null : `${reason}.`,
    proposed,
    phoneLine: `${place} · ${reason ?? (requested.takenOver !== undefined ? "taken over" : part === "answered" ? "" : author)}`.replace(/ · $/, ""),
    phoneHold: reason !== null,
    word: cell ? deskWords(cell) : null,
    outOfLane: false,
  };
}

/**
 * The desk of the Reviews batch `batch`: its review items in their parts, each part oldest first by the PR's
 * `createdAt`; `cells` holds each review item's cell state (`cellState`), which its row draws as its words.
 */
export function desk(items: readonly DeskItem[], questions: readonly DeskQuestion[], batch: BatchId | null, cells: ReadonlyMap<ItemId, CellState>): DeskView {
  const cards = new Map(questions.filter((question) => question.kind === "review" && awaits(question) && question.item !== null).map((question) => [question.item as ItemId, question]));
  // A taken-over row has no Review card: its Worker's QUESTION, PERMISSION or MERGE? is the card its press brings up.
  const workerCards = new Map(questions.filter((question) => question.kind !== "review" && awaits(question) && question.item !== null).toReversed().map((question) => [question.item as ItemId, question]));
  const parts: Record<"lane" | "oneAtATime" | "answered", DeskRow[]> = { lane: [], oneAtATime: [], answered: [] };
  const rows = items
    .flatMap((item) => (item.batch === batch && item.requestedReview !== undefined ? [{ item, requested: item.requestedReview }] : []))
    .toSorted((left, right) => Date.parse(left.requested.createdAt) - Date.parse(right.requested.createdAt) || left.item.id.localeCompare(right.item.id));
  let reading = 0;
  for (const { item, requested } of rows) {
    const part = partOf(item, requested);
    if (part === null) {
      continue;
    }
    if (part !== "answered" && item.review?.reading === true) {
      reading += 1;
    }
    const card = requested.takenOver === undefined ? cards.get(item.id) : workerCards.get(item.id);
    parts[part].push(rowOf(item, requested, part, card, cells.get(item.id)));
  }
  // Board R.4: the answered rows by who acts now, Jarvis first, then another person or CI, then you, then the merged ones.
  parts.answered.sort((left, right) => ANSWERED_ORDER.indexOf(left.word?.look ?? "idle") - ANSWERED_ORDER.indexOf(right.word?.look ?? "idle"));
  const open = parts.lane.length + parts.oneAtATime.length;
  const approve = rows.filter(({ item }) => partOf(item, item.requestedReview!) === "lane" && item.review?.lane?.approvesByItself !== true && item.review?.lane?.sending !== true).length;
  const newest = newestLaneCard(questions, batch);
  const laneCard = newest !== null && awaits(newest) ? newest.id : null;
  return { head: reading > 0 ? `Reading ${open - reading} of ${open}` : null, approve, laneCard, result: laneResult(questions, batch), ...parts };
}

/** A batch with open cards the shown chip does not show: its name, its chip, and how many. */
export type OpenCards = { batch: string; value: BatchId; count: number };

/**
 * The other batches with open cards (board R.3's "Open cards on: Sprint · 2"): on the desk, each other live batch whose
 * Items or own cards wait on the user, in the order the batches began; under another chip, the Reviews batch and its
 * count of Review cards, which show only under its chip. A card of no batch shows under every chip and is named nowhere.
 */
export function openCardsOn(
  questions: readonly Pick<DeskQuestion, "id" | "kind" | "item" | "status">[],
  {
    items,
    batches,
    shown,
    reviews,
  }: {
    items: ReadonlyMap<ItemId, { batch?: BatchId }>;
    batches: Readonly<Partial<Record<BatchId, { name: string; beganAt: number; state: string }>>>;
    shown: string;
    reviews: BatchId | null;
  },
): OpenCards[] {
  if (reviews === null) {
    return [];
  }
  const open = questions.filter(awaits);
  if (shown !== reviews) {
    const count = open.filter((question) => question.kind === "review" || laneCardBatch(question) === reviews).length;
    return count > 0 ? [{ batch: batches[reviews]?.name ?? "Reviews", value: reviews, count }] : [];
  }
  const counts = new Map<BatchId, number>();
  for (const question of open) {
    const batch = (question.item === null ? undefined : items.get(question.item)?.batch) ?? batchOfCard(question.id, batches);
    if (batch !== undefined && batch !== reviews && batches[batch] !== undefined && batches[batch]!.state !== "closed") {
      counts.set(batch, (counts.get(batch) ?? 0) + 1);
    }
  }
  return [...counts]
    .toSorted(([left], [right]) => batches[left]!.beganAt - batches[right]!.beganAt)
    .map(([value, count]) => ({ batch: batches[value]!.name, value, count }));
}

/** The batch a card of no Item is about, by its id (`<batch>-<k>`, `<batch>-rate-<k>`, `<batch>-approve-<k>`); none for another card. */
function batchOfCard(id: QuestionId, batches: Readonly<Partial<Record<BatchId, unknown>>>): BatchId | undefined {
  const head = /^(b\d+|run)-/.exec(id)?.[1] as BatchId | undefined;
  return head !== undefined && batches[head] !== undefined ? head : undefined;
}

/**
 * How many rows of each part show before "+ n more" (boards R.3 and R.4). While AFTER YOUR ANSWER is open, a desktop
 * shows two rows one at a time, as R.4 does, so the answered rows and the keys line fit a 900 px window.
 */
export function deskRowsShown({ wide, answeredOpen }: { wide: boolean; answeredOpen: boolean }): { lane: number; oneAtATime: number; answered: number } {
  return wide ? { lane: 7, oneAtATime: answeredOpen ? 2 : 4, answered: 7 } : { lane: 3, oneAtATime: 2, answered: 3 };
}
