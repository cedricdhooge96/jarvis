/* Types the page holds and the protocol does not model. */
import type { Attachment } from "../protocol/generated/Attachment";
import type { CommandType } from "../protocol/generated/CommandType";
import type { Decision } from "../protocol/generated/Decision";
import type { DeviceName } from "../protocol/generated/DeviceName";
import type { GateWord } from "../protocol/generated/GateWord";
import type { InboxId } from "../protocol/generated/InboxId";
import type { Item } from "../protocol/generated/Item";
import type { ItemId } from "../protocol/generated/ItemId";
import type { Link } from "../protocol/generated/Link";
import type { Question } from "../protocol/generated/Question";
import type { QuestionId } from "../protocol/generated/QuestionId";
import type { RequestType } from "../protocol/generated/RequestType";
import type { RowChoice } from "../protocol/generated/RowChoice";
import type { SessionActivity } from "../protocol/generated/SessionActivity";
import type { PrReadView } from "../protocol/generated/PrReadView";
import type { ReviewItemView } from "../protocol/generated/ReviewItemView";
import type { StartWait } from "../protocol/generated/StartWait";
import type { Source } from "../protocol/generated/Source";
import type { Timestamp } from "../protocol/generated/Timestamp";
import type { Workspace } from "../protocol/generated/Workspace";
import type { AskedAgain, RefusedAnswer } from "./reasked";

/**
 * What a cell, a gate, a move or a message means, never its colour: the page turns a tone into its
 * semantic colour token once (`TONES`, components/ui/tones.ts). A cell's state and an ask's kind: `start`,
 * `question`, `permission`, `plan`, `qa`, `merge`, `blocked`, `merged`, `working`, `idle`. Feedback: `success`, `danger`,
 * `progress` (under way without the user), `attention` (waits on the user), `inactive` (not in play).
 */
export type Tone =
  | "start"
  | "question"
  | "review"
  | "permission"
  | "plan"
  | "report"
  | "design"
  | "qa"
  | "merge"
  | "blocked"
  | "merged"
  | "working"
  | "idle"
  | "success"
  | "danger"
  | "progress"
  | "attention"
  | "inactive";

/** The tone of whose move a PR waits on: Jarvis, a reviewer or CI at work (cyan), Jarvis stuck, you; or merged. */
export type MoveTone = Extract<Tone, "danger" | "progress" | "attention" | "merged">;

/** The four gate words `[G1, G2, G3, G4]`. */
export type GateWords = [GateWord, GateWord, GateWord, GateWord];

/** An Item as the cell rules read it: the Item's own fields, with its key in the state doc when known. */
export type HudItem = Pick<Item, "n" | "repo" | "title" | "class" | "worker" | "pr" | "next" | "step" | "batch" | "parent" | "requestedReview"> & {
  id?: ItemId;
};

/** One line of an Item's history: when, and what. */
export type HistoryEntry = { at: Timestamp; line: string };

/**
 * An Item as `fromStore` hands it to the page: keyed, with its derived links and history list. `next` is the
 * engine's own line, empty when it wrote none: only that says the engine holds the Item. `nextLine` is what the
 * page shows as next (`nextText`), which is never empty for long and says nothing of who wrote it.
 */
export type StoredItem = Omit<Item, "links" | "next" | "history"> & {
  id: ItemId;
  links: Link[];
  next: string;
  nextLine: string;
  history: HistoryEntry[];
  /** Its start is sent and its row has not shown: the engine's `itemViews[id].startInFlight` (`startInFlight`). */
  startInFlight?: boolean;
  /** Its rating is sent and not answered: the engine's `itemViews[id].ratingInFlight` (`ratingInFlight`, Ruling R48). */
  ratingInFlight?: boolean;
  /** Why its start waits: the engine's `itemViews[id].waits` (Ruling R43, `waitsOf`); absent when nothing holds it. */
  waits?: StartWait;
  /** Whether its agent session runs a turn: the engine's `itemViews[id].session` (issue #102, `sessionOf`); absent when not read. */
  session?: SessionActivity;
  /** The newest read of its PR: the engine's `itemViews[id].prRead` (issue #128, `prReadOf`); absent before one. */
  prRead?: PrReadView;
  /** A review item's derived facts: the engine's `itemViews[id].review` (the Review desk, `reviewOf`); absent for any other Item. */
  review?: ReviewItemView;
};

/**
 * Where a Question stands with the user: `open`, `waiting` (the user answered "I need to clarify" and its
 * Item is parked, issue #14), or closed: `answered` or `dismissed`.
 */
export type QuestionStatus = "open" | "waiting" | "answered" | "dismissed";

const AWAITING_STATUSES: ReadonlySet<QuestionStatus> = new Set(["open", "waiting"]);

/** Whether a Question still takes the user's answer: open, or waiting for the user to clarify. */
export function awaitsAnswer(question: Pick<StoredQuestion, "status">): boolean {
  return AWAITING_STATUSES.has(question.status);
}

/** A Question with its key. */
export type QuestionDoc = Question & { id: QuestionId };

/** How a Question stands after the inbox: open, waiting after a clarify answer, or closed by a reply and relayed at the reply's `doneAt`. */
export type QuestionReply = {
  status: QuestionStatus;
  answer?: string | null;
  /** On a start card's Start (an old gate's Yes), the listed Items the user left out (Ruling 3B-P4); absent: none. */
  leftOut?: ItemId[];
  /** On a start card's Start, the answer's `rows`: the rows whose model or machine chip the user changed (D14); absent: none. */
  rowChoices?: RowChoice[];
  decision?: Decision;
  /** A Plan card's answer: the answer picked for each "You decide" point, in the card's order. */
  picks?: number[];
  /** The paired device an approval came from (its `via`); absent: the desktop's. */
  via?: DeviceName;
  answeredAt?: Timestamp | null;
  dismissedAt?: Timestamp | null;
  attachments?: Attachment[];
  relayedAt?: Timestamp | null;
  relayNote?: string | null;
  /** An issue draft asked again: why the last create failed (`draftRefusal`, board 4.2's FAILS); absent: none failed. */
  createRefused?: string;
};

/**
 * How a Question links to an answer the engine did not take (`refusedAnswers`): the Question asked again carries
 * the refused answer before it, the refused one the Question it was asked again as, with the note and when.
 */
export type QuestionAskedAgain = {
  refusedBefore?: RefusedAnswer;
  askedAgain?: AskedAgain;
};

/** A Question as `fromStore` hands it to the page. */
export type StoredQuestion = QuestionDoc & QuestionReply & QuestionAskedAgain;

export type StoredCommand = {
  id: InboxId;
  type: CommandType;
  item: ItemId | null;
  /** A `plan` command's: whether the Item is planned first; absent on every other type. */
  on?: boolean;
  status: "pending" | "done";
  createdAt: Timestamp;
  /** When Jarvis took it; null while pending. */
  doneAt: Timestamp | null;
  /** The note Jarvis took it with ("nothing to retry", …); null for none. */
  note: string | null;
};

/** `noted`: an Add work doc that made Items and noted the links it did not (P3 Task 8 fix round 1, I3). */
export type RequestStatus = "pending" | "accepted" | "rejected" | "noted";

export type StoredRequest = {
  id: InboxId;
  kind: RequestType;
  repo: string | null;
  text: string;
  attachments: Attachment[];
  createdAt: Timestamp;
  note: string | null;
  acceptedAt: Timestamp | null;
  doneAt: Timestamp | null;
  status: RequestStatus;
};

export type StoredMessage = {
  id: InboxId;
  item: ItemId;
  text: string;
  /** Its files, which a Retry sends again (issue #86). */
  attachments: Attachment[];
  at: Timestamp;
  doneAt: Timestamp | null;
  note: string | null;
};

/** What `fromStore` gives the renderer. */
export type StoreInputs = {
  /** The workspace of the `hud/state` doc; null before the first snapshot. */
  workspace: Workspace | null;
  items: StoredItem[];
  questions: StoredQuestion[];
  commands: StoredCommand[];
  requests: StoredRequest[];
  startDoc: { id: InboxId; source: Source; createdAt: Timestamp; doneAt: Timestamp | null; note: string | null } | null;
  messages: StoredMessage[];
  /** The Items whose newest reply is a clarify answer (`parkedItems`). */
  parked: ReadonlySet<ItemId>;
};
