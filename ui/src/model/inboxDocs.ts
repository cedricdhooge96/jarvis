/* The inbox docs the page writes. */
import type { Attachment } from "../protocol/generated/Attachment";
import type { CommandType } from "../protocol/generated/CommandType";
import type { FlowId } from "../protocol/generated/FlowId";
import type { Decision } from "../protocol/generated/Decision";
import type { AllowEntry } from "../protocol/generated/AllowEntry";
import type { FlowLayer } from "../protocol/generated/FlowLayer";
import type { LadderStep } from "../protocol/generated/LadderStep";
import type { PermissionMode } from "../protocol/generated/PermissionMode";
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { InboxId } from "../protocol/generated/InboxId";
import type { BatchId } from "../protocol/generated/BatchId";
import type { ItemId } from "../protocol/generated/ItemId";
import type { NewItems } from "../protocol/generated/NewItems";
import type { Timestamp } from "../protocol/generated/Timestamp";
import type { PlanVerdictOfUser } from "../protocol/generated/PlanVerdictOfUser";
import type { Source } from "../protocol/generated/Source";
import { AGENTS_AT_ONCE } from "./batches";
import type { PlanQuestion } from "./planCard";
import type { QuestionKind } from "./question";
import type { QuestionDoc } from "./types";
import { requestKind, namedRepo } from "./request";

/** Question kinds the user answers outside the free answer: `permission` with Allow or Deny, `plan` on its Plan card. */
const NO_TEXT_KINDS = new Set<QuestionKind>(["permission", "plan"]);

type Stamped = "at" | "doneAt" | "note";

type Fields<D> = D extends unknown ? Omit<D, Stamped> : never;

/** A new inbox doc written at `now` in milliseconds: what the page tells Jarvis, open until Jarvis sets `doneAt`. */
export function inboxDoc<D extends InboxDoc>(fields: Fields<D>, now: number): D {
  return { ...fields, at: new Date(now).toISOString(), doneAt: null, note: null } as unknown as D;
}

type Of<K extends InboxDoc["kind"]> = Extract<InboxDoc, { kind: K }>;

/** The inbox doc of an answer to an open question, with the asset records of its attachments. */
export function inboxAnswer(
  doc: Pick<QuestionDoc, "id" | "kind" | "askedAt">,
  answer: string,
  attachments: Attachment[] = [],
  now: number = Date.now(),
): Of<"answer"> {
  if (NO_TEXT_KINDS.has(doc.kind)) {
    throw new TypeError(`a ${doc.kind} question takes no answer: "${doc.id}"`);
  }
  return inboxDoc<Of<"answer">>(
    { kind: "answer", question: doc.id, questionAskedAt: doc.askedAt, answer, attachments },
    now,
  );
}

/**
 * The inbox doc of a REPORT card's Make issues (board 5.6, Ruling R16 of the ledger): the answer `Make issues` with the
 * ticked next steps, their places in the Question's `next` from 0, in order. The engine refuses none ticked.
 */
export function inboxMakeIssues(doc: Pick<QuestionDoc, "id" | "kind" | "askedAt">, ticked: readonly number[], now: number = Date.now()): Of<"answer"> {
  if (doc.kind !== "report") {
    throw new TypeError(`only a report question takes ticked steps, not a ${doc.kind} question: "${doc.id}"`);
  }
  if (ticked.length === 0) {
    throw new RangeError(`Make issues ticks one next step at least: "${doc.id}"`);
  }
  return inboxDoc<Of<"answer">>(
    { kind: "answer", question: doc.id, questionAskedAt: doc.askedAt, answer: "Make issues", ticked: ticked.toSorted((left, right) => left - right), attachments: [] },
    now,
  );
}

/**
 * The inbox doc of "I need to clarify" on a choice Question (issue #14): an answer that picks no option, with
 * `clarify` and the free answer's text, or `""`. It parks the Question's Item until a later answer or message.
 */
export function inboxClarify(doc: Pick<QuestionDoc, "id" | "kind" | "askedAt">, text: string, now: number = Date.now()): Of<"answer"> {
  if (doc.kind !== "choice") {
    throw new TypeError(`only a choice question takes a clarify, not a ${doc.kind} question: "${doc.id}"`);
  }
  return inboxDoc<Of<"answer">>(
    { kind: "answer", question: doc.id, questionAskedAt: doc.askedAt, answer: text.trim(), clarify: true, attachments: [] },
    now,
  );
}

/**
 * The inbox doc of the user's decision on a permission prompt, `allow` or `deny`; it wakes Jarvis at once. `always`, the
 * text of the Always field (the held command or a word prefix of it, D6), goes with an `allow` only: Jarvis adds it
 * to the repository's list and then allows this call.
 */
export function inboxApproval(
  doc: Pick<QuestionDoc, "id" | "kind" | "askedAt">,
  decision: Decision,
  now: number = Date.now(),
  always?: string,
): Of<"approval"> {
  if (doc.kind !== "permission") {
    throw new TypeError(`only a permission question takes an approval: "${doc.id}"`);
  }
  if (decision !== "allow" && decision !== "deny") {
    throw new RangeError(`an approval is allow or deny, not "${String(decision)}"`);
  }
  if (always !== undefined && decision !== "allow") {
    throw new RangeError("an entry for the allow list goes with an allow");
  }
  return inboxDoc<Of<"approval">>(
    { kind: "approval", question: doc.id, questionAskedAt: doc.askedAt, decision, ...(always === undefined ? {} : { always: always.trim() }) },
    now,
  );
}

/**
 * The inbox doc of the user's answer to a Plan card (board 5.2): `approve` (the Worker starts with the plan and the
 * `picks`), `change` (`text` goes to the planner, who writes the plan again) or `stop`. One pick per "You decide"
 * point, in the card's order, each the index of an answer of that point. A `change` says what to change, as the
 * engine requires; an `approve` or a `stop` carries no text.
 */
export function inboxPlanAnswer(
  doc: PlanQuestion,
  { verdict, picks, text }: { verdict: PlanVerdictOfUser; picks: readonly number[]; text?: string },
  now: number = Date.now(),
): Of<"planAnswer"> {
  if (doc.kind !== "plan") {
    throw new TypeError(`only a plan question takes a plan answer: "${doc.id}"`);
  }
  const points = doc.card.decide;
  if (picks.length !== points.length || points.some((point, at) => !Number.isInteger(picks[at]) || picks[at]! < 0 || picks[at]! >= point.answers.length)) {
    throw new RangeError(`a plan answer picks one answer for each of the ${points.length} points`);
  }
  const said = verdict === "change" ? (text ?? "").trim() : "";
  if (verdict === "change" && said === "") {
    throw new TypeError("a change to a plan says what to change");
  }
  return inboxDoc<Of<"planAnswer">>(
    { kind: "planAnswer", question: doc.id, questionAskedAt: doc.askedAt, verdict, text: said === "" ? null : said, picks: [...picks] },
    now,
  );
}

/** The inbox doc of a command for one item, or for the workspace when `item` is null. */
export function inboxCommand(type: CommandType, item: ItemId | null, now: number = Date.now()): Of<"command"> {
  return inboxDoc<Of<"command">>({ kind: "command", type, item }, now);
}

/** The inbox doc of a `plan` command (spec §2, "Plan first"): `on` whether `item` is planned before its Worker. */
export function inboxPlanCommand(item: ItemId, on: boolean, now: number = Date.now()): Of<"command"> {
  return inboxDoc<Of<"command">>({ kind: "command", type: "plan", item, on }, now);
}

/**
 * The inbox doc of a request: words for Jarvis (Add work's Describe tab, board 4.1). The repository the text's issue
 * link names wins; else `repo`, the one the user chose; else none. `hold` is "Hold for my Yes" (D5): absent, the
 * engine reads `false`.
 */
export function inboxRequest({
  text,
  attachments = [],
  repo,
  hold,
  flow,
  now = Date.now(),
}: {
  text: string;
  attachments?: Attachment[];
  repo?: string | null;
  hold?: boolean;
  /** The flow the user picked; absent: the engine's proposal. */
  flow?: FlowId;
  now?: number;
}): Of<"request"> {
  const trimmed = text.trim();
  return inboxDoc<Of<"request">>(
    {
      kind: "request",
      type: requestKind(trimmed),
      repo: namedRepo(trimmed) ?? repo ?? null,
      text: trimmed,
      attachments,
      ...(hold === undefined ? {} : { hold }),
      ...(flow === undefined ? {} : { flow }),
    },
    now,
  );
}

/**
 * The inbox doc of Add work's pasted links or picked issues (board 4.1): each an `owner/repo#n`; `hold` is "Hold for my
 * Yes" (D5); `flows` each ref's flow the user picked on its chip (absent: the engine's proposal).
 */
export function inboxAddWork({ refs, hold, flows = {}, now = Date.now() }: { refs: readonly string[]; hold: boolean; flows?: Readonly<Record<string, FlowId>>; now?: number }): Of<"addWork"> {
  if (refs.length === 0) {
    throw new RangeError("Add work adds one issue at least");
  }
  // A ref's picked flow (user-flow P4), only for a ref it sends; none picked: no `flows`, the engine proposes each.
  const picked = Object.fromEntries(Object.entries(flows).filter(([ref]) => refs.includes(ref)));
  return inboxDoc<Of<"addWork">>({ kind: "addWork", refs: [...refs], hold, ...(Object.keys(picked).length === 0 ? {} : { flows: picked }) }, now);
}

/**
 * The inbox doc of New batch (board 4.3): its source, its name (`null` or blanks: Jarvis names it after the source) and
 * its agents at once, 1 to 4. Board 4.3 has no row for the rule for new Items, so the doc carries its default: a new
 * Item asks first (`ask`).
 */
export function inboxNewBatch({ source, name, agentsAtOnce, now = Date.now() }: { source: Source; name: string | null; agentsAtOnce: number; now?: number }): Of<"newBatch"> {
  if (!Number.isInteger(agentsAtOnce) || agentsAtOnce < AGENTS_AT_ONCE.min || agentsAtOnce > AGENTS_AT_ONCE.max) {
    throw new RangeError(`a batch runs ${AGENTS_AT_ONCE.min} to ${AGENTS_AT_ONCE.max} agents at once, not ${agentsAtOnce}`);
  }
  const named = name?.trim() ?? "";
  return inboxDoc<Of<"newBatch">>(
    { kind: "newBatch", source, name: named === "" ? null : named, agentsAtOnce, newItems: "ask" },
    now,
  );
}

/**
 * The inbox doc of one change in a batch's own menu (Ruling R19), which acts at once: its agents at once (1 to 4), its
 * rule for new Items, its close (Ruling R16: its Items that have not ended go on as loose work; with `dropQuestions`,
 * issue #14, those not started stay in the closed batch and their open Questions go), or a closed batch's `remove`
 * (issue #14). What it leaves out stays as it is; `dropQuestions` and `remove` are written only when set.
 */
export function inboxBatchSettings(
  batch: BatchId,
  {
    agentsAtOnce = null,
    newItems = null,
    close = false,
    dropQuestions = false,
    remove = false,
  }: { agentsAtOnce?: number | null; newItems?: NewItems | null; close?: boolean; dropQuestions?: boolean; remove?: boolean },
  now: number = Date.now(),
): Of<"batchSettings"> {
  if (agentsAtOnce !== null && (!Number.isInteger(agentsAtOnce) || agentsAtOnce < AGENTS_AT_ONCE.min || agentsAtOnce > AGENTS_AT_ONCE.max)) {
    throw new RangeError(`a batch runs ${AGENTS_AT_ONCE.min} to ${AGENTS_AT_ONCE.max} agents at once, not ${agentsAtOnce}`);
  }
  return inboxDoc<Of<"batchSettings">>(
    { kind: "batchSettings", batch, agentsAtOnce, newItems, close, ...(dropQuestions ? { dropQuestions } : {}), ...(remove ? { remove } : {}) },
    now,
  );
}

/**
 * The inbox doc of the user's answer to an issue draft (board 4.2, D12): the draft as the user left it, and Create and
 * continue (`create`) or Continue without an issue. It names the draft's `request`, as the engine joins them.
 */
export function inboxIssueDraft(
  doc: Pick<Extract<QuestionDoc, { kind: "draft" }>, "id" | "kind" | "request">,
  { title, body, doneWhen, create }: { title: string; body: string; doneWhen: readonly string[]; create: boolean },
  now: number = Date.now(),
): Of<"issueDraft"> {
  if (doc.kind !== "draft") {
    throw new TypeError(`only an issue draft takes an issue draft answer: "${doc.id}"`);
  }
  const lines = doneWhen.map((line) => line.trim()).filter((line) => line !== "");
  if (create && title.trim() === "") {
    throw new TypeError("an issue needs a title");
  }
  return inboxDoc<Of<"issueDraft">>({ kind: "issueDraft", request: doc.request, title: title.trim(), body: body.trim(), doneWhen: lines, create }, now);
}

/** The inbox doc of the user's message to the agent of `item`, which Jarvis relays word for word. */
export function inboxMessage({
  item,
  text,
  attachments = [],
  now = Date.now(),
}: {
  item: ItemId;
  text: string;
  attachments?: Attachment[];
  now?: number;
}): Of<"message"> {
  return inboxDoc<Of<"message">>({ kind: "message", item, text: text.trim(), attachments }, now);
}

/**
 * `doc` stamped strictly after `last` (ms), the HUD's previous write: its own `at` when that is later, else 1 ms
 * after. The clock reads the time once a tick, and the engine orders docs by `at`, then by id, whose tag is random:
 * two docs of one tick (a clarify, then an answer for the same Item) would be ordered by chance.
 */
export function stampedAfter<D extends InboxDoc>(doc: D, last: number | null): D {
  const at = Date.parse(doc.at);
  return last === null || at > last ? doc : { ...doc, at: new Date(last + 1).toISOString() };
}

/** The doc id of an inbox doc: its time in milliseconds, its kind and a random tag, so ids sort by time. */
export function inboxId(doc: { at: Timestamp; kind: string }, random: () => number = Math.random): InboxId {
  return `${Date.parse(doc.at)}-${doc.kind}-${random().toString(36).slice(2, 8)}`;
}

/** The `flows` doc of `repo`'s whole layer at `now` (user-flow P4, D1): the newest taken one is the layer the engine reads. */
export function inboxFlows(repo: string, layer: FlowLayer, now: number): Of<"flows"> {
  return inboxDoc<Of<"flows">>({ kind: "flows", repo, layer }, now);
}

/** The `myDefaults` doc of these values at `now` (user-flow P4, D16): its whole layer; a value left out is the default. */
export function inboxMyDefaults(
  fields: { flows?: FlowLayer; permissionMode?: PermissionMode; allowList?: AllowEntry[]; workerFloor?: LadderStep; workerCeiling?: LadderStep },
  now: number,
): Of<"myDefaults"> {
  return inboxDoc<Of<"myDefaults">>({ kind: "myDefaults", ...fields }, now);
}
