/**
 * The Batches list in the right column (D9 P3-F A, Ruling R19): one entry per batch with a chip, its words (the chip's,
 * green once done), its state word (`done`, `all done for now`), its board error, and its own menu (board 4.3's "later
 * the batch's own menu"): agents at once, the rule for new Items and Close, each a `batchSettings` doc that acts at once.
 * A change not taken yet shows at once; a change the engine took with a note says why (no refusal is silent), and so
 * does a refused `newBatch` doc. A done batch's report opens once (`reportToOpen`); a growing batch all done for now
 * opens its report on Close. Pure: no DOM, no I/O.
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
 * A batch's Items that have not ended, which a close makes loose (Rulings R16, R12): `running` (started: a live agent,
 * or a PR its Worker made) go on as loose work; `waiting` (not started) wait for the user's Yes on a loose start card;
 * `blocked` stay blocked.
 */
export type Leaving = { running: number; waiting: number; blocked: number };

export type BatchEntry = {
  id: BatchId;
  name: string;
  label: string;
  tone: "live" | "done";
  word: "done" | "all done for now" | null;
  boardError: string | null;
  agentsAtOnce: number;
  newItems: NewItems;
  /** The note of its newest taken change when the engine refused it, with that doc's id (its ✕); null: none. */
  note: { id: string; text: string } | null;
  /** Its Items that leave it on a close (`Leaving`). */
  leaving: Leaving;
  report: "shown" | "on-close" | null;
  closing: boolean;
};

type SettingsDoc = Extract<InboxEntry, { kind: "batchSettings" }>;

/** The `batchSettings` docs of batch `id`, oldest first (ids sort by time). */
function settingsDocs(inbox: readonly InboxEntry[], id: BatchId): SettingsDoc[] {
  return inbox.filter((entry): entry is SettingsDoc => entry.kind === "batchSettings" && entry.batch === id).toSorted((left, right) => left.id.localeCompare(right.id));
}

/** Whether an Item ended for its batch: merged or skipped. The others leave it on a close (Ruling R16). */
function hasEnded(item: Pick<Item, "class">): boolean {
  return item.class === "done" || item.class === "skipped";
}

/** What the list reads of an Item: its batch and class, and its Worker and PR when it has them. */
type ListItem = Pick<Item, "batch" | "class"> & Partial<Pick<Item, "worker" | "pr">>;

/** Where an Item that has not ended goes on a close (the engine's `leaves_on_close` and `was_started`). */
function leavesAs(item: ListItem): keyof Leaving {
  const worker = item.worker ?? null;
  if (item.class === "blocked" || worker?.state === "blocked" || worker?.state === "failed") {
    return "blocked";
  }
  return worker?.state === "working" || (item.pr != null && worker !== null) ? "running" : "waiting";
}

/** The Items of batch `id` that leave it on a close, by where they go; the `leftBlocked` ones (the engine's view) stay in it, ended. */
function leavingOf(items: readonly ListItem[], id: BatchId, leftBlocked: number): Leaving {
  const leaving: Leaving = { running: 0, waiting: 0, blocked: 0 };
  for (const item of items) {
    if (item.batch === id && !hasEnded(item)) {
      leaving[leavesAs(item)] += 1;
    }
  }
  return { ...leaving, blocked: Math.max(0, leaving.blocked - leftBlocked) };
}

export type BatchFacts = {
  workspace: Pick<Workspace, "batches"> | null | undefined;
  items: readonly ListItem[];
  batchViews: Partial<Record<BatchId, BatchView>>;
  reports: Partial<Record<BatchId, BatchReport>>;
  inbox: readonly InboxEntry[];
};

/** The Batches list: each batch with a chip (`batchChips`: booting, open or done, in the order they began). */
export function batchEntries({ workspace, items, batchViews, reports, inbox }: BatchFacts): BatchEntry[] {
  const batches = workspace?.batches ?? {};
  return batchChips(workspace, items, batchViews).flatMap((chip): BatchEntry[] => {
    const batch: Batch | undefined = batches[chip.value];
    if (batch === undefined) {
      return [];
    }
    const docs = settingsDocs(inbox, batch.id);
    const waiting = docs.filter((doc) => doc.doneAt === null);
    const newest = <K extends "agentsAtOnce" | "newItems">(key: K) => waiting.toReversed().find((doc) => doc[key] !== null)?.[key] ?? null;
    const allDone = batch.state === "open" && batchViews[batch.id]?.allDone === true;
    const hasReport = reports[batch.id] !== undefined;
    return [
      {
        id: batch.id,
        name: batch.name,
        label: chip.label,
        tone: chip.tone,
        word: batch.state === "done" ? "done" : allDone ? "all done for now" : null,
        boardError: batch.boardError ?? null,
        agentsAtOnce: newest("agentsAtOnce") ?? batch.agentsAtOnce,
        newItems: newest("newItems") ?? batch.newItems,
        note: refusalOf(docs.filter((doc) => doc.doneAt !== null).at(-1)),
        leaving: leavingOf(items, batch.id, batchViews[batch.id]?.leftBlocked ?? 0),
        report: hasReport ? (batch.state === "done" ? "shown" : allDone ? "on-close" : null) : null,
        closing: waiting.some((doc) => doc.close),
      },
    ];
  });
}

/** The done batch whose report opens now: the first whose report has not opened yet in this viewer (`shown`); null: none. */
export function reportToOpen(entries: readonly BatchEntry[], shown: ReadonlySet<BatchId>): BatchId | null {
  return entries.find((entry) => entry.report === "shown" && !shown.has(entry.id))?.id ?? null;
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

/**
 * What a close does to the Items that have not ended, one sentence per group (Rulings R16, R12): "2 Items go on as
 * loose work. 3 Items wait for your Yes. 1 blocked Item stays blocked, as loose work."; null: nothing to ask.
 */
export function closeWords({ running, waiting, blocked }: Leaving): string | null {
  const parts = [
    running === 0 ? null : running === 1 ? "1 Item goes on as loose work." : `${running} Items go on as loose work.`,
    waiting === 0 ? null : waiting === 1 ? "1 Item waits for your Yes." : `${waiting} Items wait for your Yes.`,
    blocked === 0 ? null : blocked === 1 ? "1 blocked Item stays blocked, as loose work." : `${blocked} blocked Items stay blocked, as loose work.`,
  ].filter((part): part is string => part !== null);
  return parts.length === 0 ? null : parts.join(" ");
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
export function shownReports(stored: string | null): Set<BatchId> {
  try {
    const parsed: unknown = JSON.parse(stored ?? "[]");
    return new Set(Array.isArray(parsed) ? parsed.filter((id): id is string => typeof id === "string") : []);
  } catch {
    return new Set();
  }
}
