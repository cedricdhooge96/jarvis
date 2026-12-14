/**
 * The batches and their menus (D9 P3-F A, Ruling R19, issue #35): one entry per batch with a chip, its words (the chip's,
 * green once done), its state word (`done`, `all done for now`), its board error, and its own menu (board 4.3's "later
 * the batch's own menu", opened from the cog on its chip over the hive): the rule for new Items and Close, each a
 * `batchSettings` doc that acts at once. A batch has no agents at once of its own (issue #35: the machine's is the one
 * limit, Settings › Limits and usage).
 * A change not taken yet shows at once; a change the engine took with a note says why (no refusal is silent), and so
 * does a refused `newBatch` doc. A done batch's report opens once (`reportToOpen`), as does the Reviews batch's at each
 * round's end; any other growing batch all done for now opens its report on Close. A closed batch has no chip over the hive but stays in the right column's list, last, with
 * its one action, Remove (issue #14: `removeWords`), until the user removes it; that list also holds the batches with a
 * report (`listed`). Pure: no DOM, no I/O.
 */
import type { Batch } from "../protocol/generated/Batch";
import type { BatchId } from "../protocol/generated/BatchId";
import type { BatchReport } from "../protocol/generated/BatchReport";
import type { BatchView } from "../protocol/generated/BatchView";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Item } from "../protocol/generated/Item";
import type { NewItems } from "../protocol/generated/NewItems";
import type { Workspace } from "../protocol/generated/Workspace";
import { batchChips } from "./batches";
import { sourceName } from "./sources";

/** Where the viewer's storage keeps the batches whose report opened once (a JSON list of ids). */
export const REPORTS_SHOWN_KEY = "jarvisHud.reportsShown";

/** Where it keeps the refusal notes the user closed: a JSON list of their docs' ids (a `newBatch`, a `batchSettings`). */
export const REFUSAL_SEEN_KEY = "jarvisHud.refusalSeen";

/** The rule for new Items, as the menu offers it (board 4.4's start card, spec §5.4). */
export const NEW_ITEMS_OPTIONS: readonly { value: NewItems; label: string }[] = [
  { value: "ask", label: "Ask on a start card" },
  { value: "start", label: "Start" },
];

/**
 * One batch of the list: its chip's words and tone, its state word, its board error, its settings (a change not taken
 * yet shown), the note of its newest taken change, its Items that leave it on a close, its report (`shown`: a done
 * batch's, which opens once; `on-close`: a growing batch all done for now, whose report opens on Close) and whether a
 * close is on its way.
 */
/**
 * A batch's Items that leave it on a close (Rulings R16, R12, issue #14): `workers` (a live Worker, an ended Item's too)
 * run on as loose work; `started` (no live Worker, a PR its Worker made) go on as loose work; `waiting` (not started)
 * wait for the user's Yes on a loose start card; `blocked` (not started) stay blocked. `questions`: the open Questions of
 * the Items not started, which stay, or go with a close that drops them (they then stay in the closed batch).
 */
export type Leaving = { workers: number; started: number; waiting: number; blocked: number; questions: number };

export type BatchEntry = {
  id: BatchId;
  name: string;
  label: string;
  tone: "live" | "done";
  word: "done" | "all done for now" | "closed" | null;
  boardError: string | null;
  newItems: NewItems;
  /** The note of its newest taken change when the engine refused it, with that doc's id (its ✕); null: none. */
  note: { id: string; text: string } | null;
  /** Its Items that leave it on a close (`Leaving`). */
  leaving: Leaving;
  report: "shown" | "on-close" | null;
  /**
   * What the viewer keeps once the report opened by itself: the batch's id, or for the Reviews batch, which never ends,
   * `<batch>@<round's startedAt>`, so each round's report opens once.
   */
  reportKey: string;
  closing: boolean;
  /** The Items it holds (`item.batch` is its id): what a closed batch's Remove deletes. */
  count: number;
  /** Whether its Remove is on its way (a `remove` doc not taken yet). */
  removing: boolean;
};

type SettingsDoc = Extract<InboxEntry, { kind: "batchSettings" }>;

/** The `batchSettings` docs of batch `id`, oldest first (ids sort by time). */
function settingsDocs(inbox: readonly InboxEntry[], id: BatchId): SettingsDoc[] {
  return inbox.filter((entry): entry is SettingsDoc => entry.kind === "batchSettings" && entry.batch === id).toSorted((left, right) => left.id.localeCompare(right.id));
}

/** What the list reads of an Item: its batch and class, and its id, Worker and PR when it has them. */
type ListItem = Pick<Item, "batch" | "class"> & Partial<Pick<Item, "worker" | "pr">> & { id?: string };

/** What the list reads of a Question: the Item it is about. */
type ListQuestion = { item?: string | null };

/** Whether an Item's Worker is live: on it or waiting (the engine's `has_live_worker`). */
function workerLive(item: ListItem): boolean {
  return item.worker?.state === "working" || item.worker?.state === "blocked";
}

/**
 * Whether an Item leaves its batch on a close (the engine's `leaves_on_close`): it has not ended (merged or skipped), or
 * its Worker is live (issue #14: none stays in a closed batch).
 */
function leavesOnClose(item: ListItem): boolean {
  return workerLive(item) || !(item.class === "done" || item.class === "skipped");
}

/** Where an Item that leaves goes on a close (the engine's `was_started`): its live Worker runs on, a PR goes on, else it was not started. */
function leavesAs(item: ListItem): Exclude<keyof Leaving, "questions"> {
  const worker = item.worker ?? null;
  if (workerLive(item)) {
    return "workers";
  }
  if (item.pr != null && worker !== null) {
    return "started";
  }
  return item.class === "blocked" || worker?.state === "failed" ? "blocked" : "waiting";
}

/**
 * The Items of batch `id` that leave it on a close, by where they go, and the open Questions of those not started; the
 * `leftBlocked` ones (the engine's view) stay in it, ended.
 */
function leavingOf(items: readonly ListItem[], questions: readonly ListQuestion[], id: BatchId, leftBlocked: number): Leaving {
  const leaving: Leaving = { workers: 0, started: 0, waiting: 0, blocked: 0, questions: 0 };
  const unstarted = new Set<string>();
  for (const item of items) {
    if (item.batch === id && leavesOnClose(item)) {
      const group = leavesAs(item);
      leaving[group] += 1;
      if ((group === "waiting" || group === "blocked") && item.id !== undefined) {
        unstarted.add(item.id);
      }
    }
  }
  leaving.questions = questions.filter((question) => question.item != null && unstarted.has(question.item)).length;
  return { ...leaving, blocked: Math.max(0, leaving.blocked - leftBlocked) };
}

export type BatchFacts = {
  workspace: Pick<Workspace, "batches"> | null | undefined;
  items: readonly ListItem[];
  /** The open Questions; none: no Question counted. */
  questions?: readonly ListQuestion[];
  batchViews: Partial<Record<BatchId, BatchView>>;
  reports: Partial<Record<BatchId, BatchReport>>;
  inbox: readonly InboxEntry[];
};

const NO_QUESTIONS: readonly ListQuestion[] = [];

/** A closed batch's entry: its name and `closed`, its Items, its newest change's note and whether its Remove is on its way (issue #14). */
function closedEntry(batch: Batch, items: readonly ListItem[], inbox: readonly InboxEntry[]): BatchEntry {
  const docs = settingsDocs(inbox, batch.id);
  return {
    id: batch.id,
    name: batch.name,
    label: `${batch.name} · closed`,
    tone: "live",
    word: "closed",
    boardError: null,
    newItems: batch.newItems,
    note: refusalOf(docs.filter((doc) => doc.doneAt !== null).at(-1)),
    leaving: { workers: 0, started: 0, waiting: 0, blocked: 0, questions: 0 },
    report: null,
    reportKey: batch.id,
    closing: false,
    count: items.filter((item) => item.batch === batch.id).length,
    removing: docs.some((doc) => doc.doneAt === null && doc.remove === true),
  };
}

/**
 * The Batches list: each batch with a chip (`batchChips`: booting, open or done, in the order they began), then each
 * closed batch, in the order they began (issue #14: its Remove).
 */
export function batchEntries({ workspace, items, questions = NO_QUESTIONS, batchViews, reports, inbox }: BatchFacts): BatchEntry[] {
  const batches = workspace?.batches ?? {};
  const closed = Object.values(batches)
    .filter((batch): batch is Batch => batch !== undefined && batch.state === "closed")
    .toSorted((left, right) => left.beganAt - right.beganAt)
    .map((batch) => closedEntry(batch, items, inbox));
  const chipped = batchChips(workspace, items, batchViews).flatMap((chip): BatchEntry[] => {
    const batch: Batch | undefined = batches[chip.value];
    if (batch === undefined) {
      return [];
    }
    const docs = settingsDocs(inbox, batch.id);
    const waiting = docs.filter((doc) => doc.doneAt === null);
    const newest = waiting.toReversed().find((doc) => doc.newItems !== null)?.newItems ?? null;
    const allDone = batch.state === "open" && batchViews[batch.id]?.allDone === true;
    const hasReport = reports[batch.id] !== undefined;
    // Design §5.13: a round's end is the Reviews batch's "done", so its report opens by itself, once per round.
    const round = batch.source.type === "reviews" ? batchViews[batch.id]?.round : undefined;
    const roundEnded = round?.ended === true;
    return [
      {
        id: batch.id,
        name: batch.name,
        label: chip.label,
        tone: chip.tone,
        word: batch.state === "done" ? "done" : allDone ? "all done for now" : null,
        boardError: batch.boardError ?? null,
        newItems: newest ?? batch.newItems,
        note: refusalOf(docs.filter((doc) => doc.doneAt !== null).at(-1)),
        leaving: leavingOf(items, questions, batch.id, batchViews[batch.id]?.leftBlocked ?? 0),
        report: hasReport ? (batch.state === "done" || roundEnded ? "shown" : allDone ? "on-close" : null) : null,
        reportKey: round ? `${batch.id}@${round.startedAt}` : batch.id,
        closing: waiting.some((doc) => doc.close),
        count: items.filter((item) => item.batch === batch.id).length,
        removing: false,
      },
    ];
  });
  return [...chipped, ...closed];
}

/**
 * What of a batch is open (issue #35): its menu (over the hive, from the cog on its chip; a closed batch's in the right
 * column), or its report (in the right column; `reveal`: brought into view once, as one opened from the menu is). Null:
 * none.
 */
export type BatchOpened = { batch: BatchId; part: "menu" | "report"; reveal?: boolean } | null;

/**
 * Whether a batch is listed in the right column (issue #35): a closed batch, for its Remove, and a batch with a report (a
 * done batch's, a growing batch's all done for now), whose chip there opens it. Every other batch's menu opens from the
 * cog on its chip over the hive only.
 */
export function listed(entry: Pick<BatchEntry, "word" | "report">): boolean {
  return entry.word === "closed" || entry.report !== null;
}

/**
 * The key an open report is kept by, so it does not open by itself again; null: not kept. The Reviews batch's report
 * counts only once its round ended: open in the middle of a round (left open as the next round starts, or opened from
 * the menu), keeping the round's key would stop that round's end from opening it.
 */
export function keptAsOpened(entry: Pick<BatchEntry, "id" | "report" | "reportKey">): string | null {
  return entry.report === "shown" || entry.reportKey === entry.id ? entry.reportKey : null;
}

/**
 * The done batch whose report opens now: the first whose report has not opened yet in this viewer (`shown` holds each
 * `reportKey`); null: none.
 */
export function reportToOpen(entries: readonly Pick<BatchEntry, "id" | "report" | "reportKey">[], shown: ReadonlySet<string>): BatchId | null {
  return entries.find((entry) => entry.report === "shown" && !shown.has(entry.reportKey))?.id ?? null;
}

/**
 * The newest `newBatch` doc when the engine refused it (taken with a note, no batch made), in words: "New batch epic
 * #52 not made: <note>"; null when it made its batch or waits.
 */
export function refusedBatch(inbox: readonly InboxEntry[]): { id: string; text: string } | null {
  const newest = inbox
    .filter((entry): entry is Extract<InboxEntry, { kind: "newBatch" }> => entry.kind === "newBatch")
    .toSorted((left, right) => left.id.localeCompare(right.id))
    .at(-1);
  if (newest === undefined || newest.doneAt === null || newest.note === null || (newest.batch ?? null) !== null) {
    return null;
  }
  return { id: newest.id, text: `New batch ${newest.name ?? sourceName(newest.source)} not made: ${newest.note}` };
}

/** `n` of `one` (`many` for any other count), or null for none: "1 Item", "74 Items". */
function counted(n: number, one: string, many: string): string | null {
  return n === 0 ? null : n === 1 ? `1 ${one}` : `${n} ${many}`;
}

/**
 * What a close does (issue #14, Rulings R16, R12): first what Jarvis stops, then what goes on, one sentence per group;
 * null: nothing to ask. Kept (`drop` false): "Jarvis stops the start of 74 Items. 2 Workers run on as loose work. 74
 * Items wait for your Yes. 87 open Questions stay." With `drop` (a close that drops the Questions): "Jarvis stops the
 * rating and the start of 74 Items: they stay in the closed batch. 2 Workers run on as loose work. 87 open Questions go."
 */
export function closeWords({ workers, started, waiting, blocked, questions }: Leaving, drop: boolean): string | null {
  const unstarted = counted(waiting + blocked, "Item", "Items");
  const asked = counted(questions, "open Question", "open Questions");
  const stops =
    unstarted === null
      ? null
      : drop
        ? `Jarvis stops the rating and the start of ${unstarted}: ${waiting + blocked === 1 ? "it stays" : "they stay"} in the closed batch.`
        : `Jarvis stops the start of ${unstarted}.`;
  const parts = [
    stops,
    counted(workers, "Worker runs on as loose work.", "Workers run on as loose work."),
    counted(started, "Item with a PR goes on as loose work.", "Items with a PR go on as loose work."),
    drop ? null : counted(waiting, "Item waits for your Yes.", "Items wait for your Yes."),
    drop ? null : counted(blocked, "blocked Item stays blocked, as loose work.", "blocked Items stay blocked, as loose work."),
    asked === null ? null : `${asked} ${questions === 1 ? (drop ? "goes" : "stays") : drop ? "go" : "stay"}.`,
  ].filter((part): part is string => part !== null);
  return parts.length === 0 ? null : parts.join(" ");
}

/**
 * What a closed batch's Remove deletes (issue #14), and what it never touches: "Jarvis deletes iteration 12, its 48
 * Items, their Questions and its report. GitHub keeps every issue and PR as they are."
 */
export function removeWords({ name, count }: Pick<BatchEntry, "name" | "count">): string {
  const held = counted(count, "Item", "Items");
  const what = held === null ? "its report" : `its ${held}, their Questions and its report`;
  return `Jarvis deletes ${name}, ${what}. GitHub keeps every issue and PR as they are.`;
}

/** A taken change's refusal: its id and note; null when it was taken with no note. */
function refusalOf(doc: SettingsDoc | undefined): { id: string; text: string } | null {
  return doc?.note == null ? null : { id: doc.id, text: doc.note };
}

/** The refusal notes the viewer closed, from the viewer's storage (`REFUSAL_SEEN_KEY`); a value that does not read is none. */
export function seenNotes(stored: string | null): string[] {
  try {
    const parsed: unknown = JSON.parse(stored ?? "[]");
    return Array.isArray(parsed) ? parsed.filter((id): id is string => typeof id === "string") : [];
  } catch {
    // An older value: one id as it was written.
    return stored === null ? [] : [stored];
  }
}

/** The batches whose report opened, from the viewer's storage (`REPORTS_SHOWN_KEY`); a value that does not read is none. */
export function shownReports(stored: string | null): Set<string> {
  try {
    const parsed: unknown = JSON.parse(stored ?? "[]");
    return new Set(Array.isArray(parsed) ? parsed.filter((id): id is string => typeof id === "string") : []);
  } catch {
    return new Set();
  }
}
