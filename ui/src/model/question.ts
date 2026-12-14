import type { HudState } from "../protocol/generated/HudState";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { InboxId } from "../protocol/generated/InboxId";
import type { ItemId } from "../protocol/generated/ItemId";
import type { Question } from "../protocol/generated/Question";
import type { QuestionId } from "../protocol/generated/QuestionId";
import type { SnapshotFrame } from "../protocol/generated/SnapshotFrame";
import type { Timestamp } from "../protocol/generated/Timestamp";
import type { QuestionStatus } from "./types";

export type QuestionKind = Question["kind"];

/** What the HUD needs of an open Question to place it: its kind and the Item it is about. */
export type OpenQuestion = { kind: QuestionKind; item: ItemId | null };

/** An inbox doc that answers a Question: an answer, a dismiss, an approval or a Plan card's answer. */
export type Reply = Extract<InboxEntry, { kind: "answer" | "dismiss" | "approval" | "planAnswer" | "reviewAnswer" }>;

function isReply(entry: InboxEntry): entry is Reply {
  return entry.kind === "answer" || entry.kind === "dismiss" || entry.kind === "approval" || entry.kind === "planAnswer" || entry.kind === "reviewAnswer";
}

/** The replies of an inbox by the Question they name, each list oldest first (`at`, then id). */
export type ReplyIndex = ReadonlyMap<QuestionId, readonly Reply[]>;

export function replyIndex(inbox: readonly InboxEntry[]): ReplyIndex {
  const byQuestion = new Map<QuestionId, Reply[]>();
  for (const entry of inbox.filter(isReply).toSorted(byTime)) {
    byQuestion.set(entry.question, [...(byQuestion.get(entry.question) ?? []), entry]);
  }
  return byQuestion;
}

/** Oldest first: by `at`, then by id in code-unit order (the engine's byte order for its ASCII ids). */
export function byTime(left: { at: Timestamp; id: string }, right: { at: Timestamp; id: string }): number {
  return (Date.parse(left.at) || 0) - (Date.parse(right.at) || 0) || (left.id < right.id ? -1 : left.id > right.id ? 1 : 0);
}

/**
 * Oldest first in the engine's taking order (`InboxDoc::taking_order`, W3): a doc not taken yet is the newest,
 * then the later `doneAt` (the engine's clock), then `byTime`. "The newest" settings doc goes by it: two devices
 * write them, each stamping `at` with its own clock.
 */
export function byTaking(
  left: { at: Timestamp; id: string; doneAt: Timestamp | null },
  right: { at: Timestamp; id: string; doneAt: Timestamp | null },
): number {
  if (left.doneAt === null || right.doneAt === null) {
    return Number(left.doneAt === null) - Number(right.doneAt === null) || byTime(left, right);
  }
  return (Date.parse(left.doneAt) || 0) - (Date.parse(right.doneAt) || 0) || byTime(left, right);
}

/**
 * The reply that closes a Question: the newest answer, dismiss or approval for its id that names its
 * `askedAt` (`questionAskedAt`), so a reply to an earlier Question under the same id does not close it. Null while
 * the Question is open. (The rule for a reply from before `questionAskedAt` is gone: the engine requires the
 * field.)
 */
export function replyTo(index: ReplyIndex, id: QuestionId, askedAt: Timestamp): Reply | null {
  return (index.get(id) ?? []).findLast((reply) => reply.questionAskedAt === askedAt) ?? null;
}

/**
 * Whether a reply is a clarify answer (issue #14): the user needs to clarify first and picked no
 * option. It leaves its Question waiting for the user, not answered.
 */
export function isClarify(reply: Reply | null): boolean {
  return reply?.kind === "answer" && reply.clarify === true;
}

/** Whether `reply` closes its Question: any reply but a clarify answer. */
export function closes(reply: Reply | null): reply is Reply {
  return reply !== null && !isClarify(reply);
}

/**
 * The Items the user parked (the engine's `domain::park::parked`): those whose newest reply is a
 * clarify answer. An Item's replies are the answers to its Questions, each matched to the Question
 * as it was asked (its id and exact `askedAt`), and the `message` docs for it; the newest is the
 * later `at`, the later id on a tie (`byTime`). Derived, never stored.
 */
export function parkedItems(state: Pick<HudState, "items" | "questions">, inbox: readonly InboxEntry[]): Set<ItemId> {
  const newest = new Map<ItemId, InboxEntry>();
  const clarifies = new Set<InboxEntry>();
  for (const entry of inbox.toSorted(byTime)) {
    const item = repliedItem(state, entry);
    if (item !== null && Object.hasOwn(state.items, item)) {
      newest.set(item, entry);
      if (entry.kind === "answer" && entry.clarify === true) {
        clarifies.add(entry);
      }
    }
  }
  return new Set([...newest].filter(([, entry]) => clarifies.has(entry)).map(([item]) => item));
}

/** The Item `entry` replies about: an answer to one of its Questions as asked, or a message for it. */
function repliedItem(state: Pick<HudState, "questions">, entry: InboxEntry): ItemId | null {
  if (entry.kind === "message") {
    return entry.item;
  }
  if (entry.kind !== "answer" || !Object.hasOwn(state.questions, entry.question)) {
    return null;
  }
  const asked = state.questions[entry.question];
  return asked?.askedAt === entry.questionAskedAt ? asked.item : null;
}

/**
 * Where a request's "which repository?" Question belongs: the Item the request became (`item` on the request doc,
 * written once Jarvis accepts it).
 */
export function requestQuestionItems(inbox: readonly InboxEntry[]): Map<QuestionId, ItemId> {
  const items = new Map<QuestionId, ItemId>();
  for (const entry of inbox) {
    if (entry.kind === "request" && entry.question && entry.item) {
      items.set(entry.question, entry.item);
    }
  }
  return items;
}

/**
 * The user's answer to an issue draft (board 4.2): an `issueDraft` doc. It names the draft's `request`, not the
 * Question, so it is no `Reply`: `draftReplyTo` joins them.
 */
export type DraftReply = Extract<InboxEntry, { kind: "issueDraft" }>;

/** The `issueDraft` docs of each request, oldest first (`byTime`), by the request's id. */
export type DraftReplies = ReadonlyMap<InboxId, readonly DraftReply[]>;

export function draftReplies(inbox: readonly InboxEntry[]): DraftReplies {
  const byRequest = new Map<InboxId, DraftReply[]>();
  for (const entry of inbox.filter((each): each is DraftReply & { id: InboxId } => each.kind === "issueDraft").toSorted(byTime)) {
    byRequest.set(entry.request, [...(byRequest.get(entry.request) ?? []), entry]);
  }
  return byRequest;
}

/**
 * The answer of a draft Question: the newest `issueDraft` doc of its request that Jarvis has not taken yet, or took at
 * or after the Question was asked. A doc taken before (the create the code host refused, board 4.2's FAILS, which
 * Jarvis asks again) answers an earlier draft, not this one. Both times are the engine's clock.
 */
export function draftReplyTo(replies: DraftReplies, { request, askedAt }: { request: InboxId; askedAt: Timestamp }): DraftReply | null {
  const asked = Date.parse(askedAt);
  return (replies.get(request) ?? []).findLast((reply) => reply.doneAt === null || Date.parse(reply.doneAt) >= asked) ?? null;
}

/**
 * Why the last create of a draft Question's request failed: the note of the newest `issueDraft` doc of that request
 * that Jarvis took before the Question was asked (board 4.2's FAILS: the code host refused the create, and Jarvis asks
 * the draft again). Null when no such doc has a note.
 */
export function draftRefusal(replies: DraftReplies, { request, askedAt }: { request: InboxId; askedAt: Timestamp }): string | null {
  const asked = Date.parse(askedAt);
  const before = (replies.get(request) ?? []).filter((reply) => reply.doneAt !== null && Date.parse(reply.doneAt) < asked);
  const note = before.at(-1)?.note?.trim() ?? "";
  return note === "" ? null : note;
}

/**
 * The Questions still waiting for the user, in the order of `state.questions`: those with no reply
 * (`replyTo`) or a clarify answer as theirs (`closes`); an issue draft, while no `issueDraft` doc answers it
 * (`draftReplyTo`). A request's "which repository?" Question belongs to the Item the request became.
 */
export function openQuestions(frame: SnapshotFrame): Map<QuestionId, OpenQuestion> {
  const replies = replyIndex(frame.inbox);
  const drafts = draftReplies(frame.inbox);
  const itemOfRequestQuestion = requestQuestionItems(frame.inbox);
  const open = new Map<QuestionId, OpenQuestion>();
  for (const [id, question] of Object.entries(frame.state.questions)) {
    const answered = question.kind === "draft" ? draftReplyTo(drafts, question) !== null : closes(replyTo(replies, id, question.askedAt));
    if (!answered) {
      open.set(id, { kind: question.kind, item: question.item ?? itemOfRequestQuestion.get(id) ?? null });
    }
  }
  return open;
}

/** What `relayingItems` reads of a Question: its kind, its Item, where it stands and when its reply was relayed. */
export type RelayedQuestion = { kind: QuestionKind; item: ItemId | null; status: QuestionStatus; relayedAt?: Timestamp | null; evidence?: unknown };

/** How the `evidence` of a Question a Worker asked starts: its `QUESTION:` line's (`worker::asker`) or its input wait's (`worker::INPUT_WAIT_LEAD`). */
const WORKER_ASKED: readonly string[] = ["asked by worker ", "The agent waits for input."];

/** Whether `question` is one its Item's Worker asked (a `text` or `choice` with the engine's evidence): its answer is queued for the Worker. */
function askedByWorker({ kind, evidence }: Pick<RelayedQuestion, "kind" | "evidence">): boolean {
  return (kind === "text" || kind === "choice") && typeof evidence === "string" && WORKER_ASKED.some((lead) => evidence.startsWith(lead));
}

/**
 * The Items whose answer is on its way to the Worker: the user answered the Item's `qa` card (issue #30) or a question
 * its Worker asked (issue #143) and the engine has not taken the answer yet. The engine takes it when it relays it at the Worker's next read
 * (`rules::delivered`, the doc's `doneAt`), and the Worker's next turn starts then. A dismiss and a clarify answer
 * relay nothing.
 */
export function relayingItems(questions: Iterable<RelayedQuestion>): Set<ItemId> {
  const items = new Set<ItemId>();
  for (const question of questions) {
    const { kind, item, status, relayedAt } = question;
    if ((kind === "qa" || askedByWorker(question)) && item !== null && status === "answered" && !relayedAt) {
      items.add(item);
    }
  }
  return items;
}

/** `relayingItems` of a snapshot: each Question with the reply that closes it (`replyTo`, `closes`). */
export function relayingInFrame(frame: Pick<SnapshotFrame, "state" | "inbox">): Set<ItemId> {
  const replies = replyIndex(frame.inbox);
  return relayingItems(
    Object.entries(frame.state.questions).flatMap(([id, question]): RelayedQuestion[] => {
      const reply = replyTo(replies, id, question.askedAt);
      if (!closes(reply)) {
        return [];
      }
      const evidence = "evidence" in question ? question.evidence : undefined;
      return [{ kind: question.kind, item: question.item, status: reply.kind === "dismiss" ? "dismissed" : "answered", relayedAt: reply.doneAt, evidence }];
    }),
  );
}

/**
 * The ids of `open` that `seen` does not hold; a null `seen` (the first snapshot) gives none, so a start or a
 * reload is quiet.
 */
export function unseenIds(seen: ReadonlySet<QuestionId> | null, open: Iterable<QuestionId>): QuestionId[] {
  return seen === null ? [] : [...open].filter((id) => !seen.has(id));
}
