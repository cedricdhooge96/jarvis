/* From the store to the page. */
import type { HudState } from "../protocol/generated/HudState";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Workspace } from "../protocol/generated/Workspace";
import type { ItemView } from "../protocol/generated/ItemView";
import { isObject } from "./json";
import { byTaking, byTime, draftRefusal, draftReplies, draftReplyTo, isClarify, parkedItems, replyIndex, replyTo, requestQuestionItems, type DraftReply, type Reply, type ReplyIndex } from "./question";
import type { ItemId } from "../protocol/generated/ItemId";
import type { QuestionId } from "../protocol/generated/QuestionId";
import { issueRefOf } from "./addWork";
import type { HistoryEntry, QuestionReply, RequestStatus, StoreInputs, StoredItem, StoredQuestion, StoredCommand, StoredRequest, StoredMessage } from "./types";
import { awaitsAnswer } from "./types";
import { itemLinks } from "./items";
import { asksByItem, firstAsk } from "./ask";
import { nextText } from "./prMove";
import { waitsOf } from "./held";
import { prReadOf, reviewOf, startInFlight } from "./starting";
import { REVIEW_ANSWER_WORDS } from "./reviewCard";
import { refusedAnswers, type AskedAgain } from "./reasked";

function entriesOf<T extends object>(map: Record<string, T> | null | undefined): [string, T][] {
  return Object.entries(isObject(map) ? map : {}).filter((entry): entry is [string, T] => isObject(entry[1]));
}

/** A state's workspace; a state written without one (an older test's) reads an empty one, as the engine reads it. */
function workspaceOf(stateDoc: HudState): Workspace {
  return isObject(stateDoc.workspace) ? stateDoc.workspace : { batches: {}, looseBeganAt: null, paused: null };
}

const HISTORY_KEY = /^\d{13}$/;

/**
 * A history map from event time in milliseconds to its line, as a list oldest first. A key that is no 13-digit
 * time is left out: a digit added as text ("<ms>1") is still a valid date, centuries away, and would sort last.
 */
function historyList(history: unknown): HistoryEntry[] {
  return Object.entries(isObject(history) ? history : {})
    .filter(([key]) => HISTORY_KEY.test(key))
    .map(([key, line]): [Date, unknown] => [new Date(Number(key)), line])
    .filter(([at]) => Number.isFinite(at.getTime()))
    .toSorted(([left], [right]) => left.getTime() - right.getTime())
    .map(([at, line]) => ({ at: at.toISOString(), line: String(line) }));
}

/** What a closed Plan card says of the answer taken: "Approved" ("Approved, run after", issue #94), "Change: <text>" or "Stopped". */
function planAnswerWords({ verdict, text, runAfter }: Extract<Reply, { kind: "planAnswer" }>): string {
  return verdict === "approve" ? (runAfter ? "Approved, run after" : "Approved") : verdict === "stop" ? "Stopped" : `Change: ${text ?? ""}`;
}

/** What a closed Review card says of the answer taken: "Approve", "Take over", or "Request changes: <text>" with the review's text. */
function reviewAnswerWords({ answer, body }: Extract<Reply, { kind: "reviewAnswer" }>): string {
  const word = REVIEW_ANSWER_WORDS[answer];
  return body ? `${word}: ${body}` : word;
}

/** How a Question stands with its newest reply (`replyTo`); `isParked`: its Item is parked (`parkedItems`). */
function replyStatus(reply: Reply | null, isParked: boolean): QuestionReply {
  if (!reply) {
    return { status: "open" };
  }
  // A clarify answer closes nothing: the Question waits for the user while its Item is parked,
  // and is open again once a later message or answer for the Item lets it go (`domain::park`).
  if (isClarify(reply)) {
    return { status: isParked ? "waiting" : "open" };
  }
  const relay = { relayedAt: reply.doneAt ?? null, relayNote: reply.note ?? null };
  if (reply.kind === "dismiss") {
    return { status: "dismissed", dismissedAt: reply.at, ...relay };
  }
  if (reply.kind === "approval") {
    const answer = reply.decision === "allow" ? "Allowed" : "Denied";
    const via = reply.via ? { via: reply.via } : {};
    return { status: "answered", answer, decision: reply.decision, ...via, answeredAt: reply.at, attachments: [], ...relay };
  }
  if (reply.kind === "reviewAnswer") {
    return { status: "answered", answer: reviewAnswerWords(reply), answeredAt: reply.at, attachments: [], ...relay };
  }
  if (reply.kind === "planAnswer") {
    const via = reply.via ? { via: reply.via } : {};
    return { status: "answered", answer: planAnswerWords(reply), picks: reply.picks, ...via, answeredAt: reply.at, attachments: [], ...relay };
  }
  return {
    status: "answered",
    answer: reply.answer,
    ...(reply.leftOut ? { leftOut: reply.leftOut } : {}),
    ...(reply.rows ? { rowChoices: reply.rows } : {}),
    answeredAt: reply.at,
    attachments: reply.attachments ?? [],
    ...relay,
  };
}

/** How an issue draft stands with the user's `issueDraft` doc (`draftReplyTo`): open until one answers it; with why the last create failed (`draftRefusal`). */
function draftStatus(reply: DraftReply | null, refused: string | null): QuestionReply {
  const why = refused === null ? {} : { createRefused: refused };
  if (!reply) {
    return { status: "open", ...why };
  }
  return {
    status: "answered",
    answer: reply.create ? "Create the issue" : "Continue without an issue",
    answeredAt: reply.at,
    attachments: [],
    relayedAt: reply.doneAt ?? null,
    relayNote: reply.note ?? null,
    ...why,
  };
}

/**
 * The Questions with their asked-again links (`refusedAnswers`, over every reply in `replies`): the refused answer
 * before one, and on the refused one the Question it was asked again as.
 */
function withAskedAgain(questions: StoredQuestion[], replies: ReplyIndex): StoredQuestion[] {
  const links = refusedAnswers(questions, replies);
  // A card asked again under its own id (the flow file card's, Ruling R37) is open again: it carries only the refusal.
  const askedAgain = new Map([...links].flatMap(([again, { question, note, at }]): [QuestionId, AskedAgain][] => (again === question ? [] : [[question, { question: again, note, at }]])));
  return questions.map((question) => {
    const refusedBefore = links.get(question.id);
    const again = askedAgain.get(question.id);
    return refusedBefore || again
      ? { ...question, ...(refusedBefore ? { refusedBefore } : {}), ...(again ? { askedAgain: again } : {}) }
      : question;
  });
}

/**
 * Accepted once Jarvis names the new item; pending until Jarvis took it, or while its "which repository?"
 * question is open; rejected when Jarvis took it with a reason (`note`) and no item, also after that question.
 */
function requestStatus(doc: Extract<InboxEntry, { kind: "request" }>): RequestStatus {
  if (doc.item) {
    return "accepted";
  }
  if (!doc.doneAt) {
    return "pending";
  }
  return doc.question && !doc.note ? "pending" : "rejected";
}

/** Whether `note` names the issue `ref` (`owner/repo#n`) whole: `#4` is not `#45` (fix round 2, I3b). */
function names(note: string, ref: string): boolean {
  let at = note.indexOf(ref);
  while (at >= 0) {
    const next = note.charAt(at + ref.length);
    if (!/[0-9]/.test(next)) {
      return true;
    }
    at = note.indexOf(ref, at + 1);
  }
  return false;
}

/**
 * A taken `addWork` doc with Jarvis's note (board 4.1's FAILS: "No access: <the code host's reason>", or a link it did not
 * add) as a request the hive shows until Dismiss deletes it (the engine keeps such a doc in its slice until then, P3 Task
 * 8). The engine takes a failed or closed link out of `items` (fix round 2, I3b), so `items` alone decides (fix round 3):
 * empty, `rejected`; else `noted`, its text only the links that did not come in. A link still being read is in `items`
 * and not yet an Item, so the state is no guide. Any other `addWork` doc shows nothing.
 */
function notedAddWork(doc: Extract<InboxEntry, { kind: "addWork" }>): StoredRequest[] {
  if (doc.doneAt === null || doc.note === null) {
    return [];
  }
  const note = doc.note;
  const made = doc.items ?? [];
  const failed = doc.refs.filter((ref) => {
    const named = issueRefOf(ref);
    if (named === null) {
      return true;
    }
    const item = `${named.repo.replace("/", "-")}-${named.number}`.toLowerCase();
    return !made.some((id) => id.toLowerCase() === item) || names(note, `${named.repo}#${named.number}`);
  });
  return [
    {
      id: doc.id,
      kind: "issue",
      repo: null,
      text: `Add work: ${(made.length === 0 ? doc.refs : failed).join(" ")}`,
      attachments: [],
      createdAt: doc.at,
      note,
      acceptedAt: null,
      doneAt: doc.doneAt,
      status: made.length === 0 ? "rejected" : "noted",
    },
  ];
}

function ofKind<K extends InboxEntry["kind"]>(inbox: readonly InboxEntry[], kind: K): Extract<InboxEntry, { kind: K }>[] {
  return inbox.filter((doc): doc is Extract<InboxEntry, { kind: K }> => doc.kind === kind);
}

/**
 * The HUD's inputs from the store, in the shapes the renderer takes: the `hud/state` doc Jarvis writes and the
 * `inbox` docs the page writes (each with its `id`). A question with an answer, dismiss or approval doc is
 * closed (an issue draft by an `issueDraft` doc of its request, `draftReplyTo`), relayed at that doc's `doneAt` (`replyTo`); a request's question takes the item the request became; an
 * item gets its derived links, next line and history list.
 */
export function fromStore(stateDoc: HudState | null | undefined, inbox: readonly InboxEntry[], itemViews?: Partial<Record<ItemId, Pick<ItemView, "startInFlight" | "waits" | "prRead" | "review">>>): StoreInputs {
  const replies = replyIndex(inbox);
  const drafts = draftReplies(inbox);
  // The `newBatch` doc the engine took last, as its slice keeps it (`byTaking`), whatever its writer's clock.
  const newestStart = ofKind(inbox, "newBatch").toSorted(byTaking).at(-1);
  const itemOfRequestQuestion = requestQuestionItems(inbox);
  // The state as `entriesOf` reads it, so a partial or malformed doc parks nothing rather than throwing.
  const parked = parkedItems({ items: Object.fromEntries(entriesOf(stateDoc?.items)), questions: Object.fromEntries(entriesOf(stateDoc?.questions)) }, inbox);
  const questions = withAskedAgain(
      entriesOf(stateDoc?.questions).map(
        ([id, question]): StoredQuestion => {
          const status =
            question.kind === "draft"
              ? draftStatus(draftReplyTo(drafts, question), draftRefusal(drafts, question))
              : replyStatus(replyTo(replies, id, question.askedAt), question.item !== null && parked.has(question.item));
          // A Review card always names its Item, so only another kind takes its request's.
          return question.kind === "review"
            ? { ...question, id, ...status }
            : { ...question, item: question.item ?? itemOfRequestQuestion.get(id) ?? null, id, ...status };
        },
      ),
      replies,
    );
  // The asks open now, so an Item whose card waits on the user says so (`nextText`).
  const asks = asksByItem(questions.filter(awaitsAnswer));
  return {
    workspace: stateDoc ? workspaceOf(stateDoc) : null,
    items: entriesOf(stateDoc?.items).map(([id, entry]): StoredItem => {
      const item = { ...entry, id, startInFlight: startInFlight(itemViews, id as ItemId), ...waitsOf(itemViews, id as ItemId), ...prReadOf(itemViews, id as ItemId), ...reviewOf(itemViews, id as ItemId) };
      return { ...item, links: itemLinks(item), next: entry.next ?? "", nextLine: nextText(item, firstAsk(asks.get(id as ItemId) ?? [])), history: historyList(entry.history) };
    }),
    questions,
    commands: ofKind(inbox, "command").map(
      (doc): StoredCommand => ({
        id: doc.id,
        type: doc.type,
        item: doc.item,
        ...(doc.on === undefined ? {} : { on: doc.on }),
        status: doc.doneAt ? "done" : "pending",
        createdAt: doc.at,
        doneAt: doc.doneAt,
        note: doc.note,
      }),
    ),
    requests: ofKind(inbox, "request").map(
      (doc): StoredRequest => ({
        id: doc.id,
        kind: doc.type,
        repo: doc.repo ?? null,
        text: doc.text,
        attachments: doc.attachments ?? [],
        createdAt: doc.at,
        note: doc.note ?? null,
        acceptedAt: doc.item ? (doc.doneAt ?? null) : null,
        doneAt: doc.doneAt ?? null,
        status: requestStatus(doc),
      }),
    ).concat(ofKind(inbox, "addWork").flatMap(notedAddWork)),
    startDoc: newestStart
      ? {
          id: newestStart.id,
          source: newestStart.source,
          createdAt: newestStart.at,
          doneAt: newestStart.doneAt ?? null,
          note: newestStart.note ?? null,
        }
      : null,
    parked,
    messages: ofKind(inbox, "message")
      .toSorted(byTime)
      .map(
        (doc): StoredMessage => ({
          id: doc.id,
          item: doc.item,
          text: String(doc.text ?? ""),
          attachments: doc.attachments ?? [],
          at: doc.at,
          doneAt: doc.doneAt ?? null,
          note: doc.note ?? null,
        }),
      ),
  };
}
