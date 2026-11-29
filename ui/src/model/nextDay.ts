/**
 * The next-day strip (board 7.1, D8 P3-E A): after the HUD was away an hour or more (the app closed, the window hidden,
 * or the screen locked), a strip above Needs you says what happened since: the Items merged, the Items that ask the user,
 * and the Items that blocked. It stays until Show (which filters the hive to those Items, under the away chip) or ✕.
 * Pure: no DOM, no I/O; `hooks/useAway.ts` keeps the times in the viewer's storage.
 */
import linesJson from "../../../fixtures/hud-lines.json" with { type: "json" };
import type { BatchChip, ChipValue } from "./batches";
import { ALL, underChip } from "./batches";
import { historyTime } from "./time";
import type { Timestamp } from "../protocol/generated/Timestamp";
import type { ItemId } from "../protocol/generated/ItemId";
import type { QuestionStatus } from "./types";
import type { AnyHistory } from "./workspace";

/** How long the HUD must be away before the strip shows: an hour (D8). */
export const AWAY_AFTER_MS = 60 * 60 * 1000;

/** Where the viewer's storage keeps when the HUD last showed while visible (ms). */
export const SEEN_AT_KEY = "jarvisHud.seenAt";

/** Where it keeps the start of a break the strip shows, until Show or ✕ (ms). */
export const AWAY_SINCE_KEY = "jarvisHud.awaySince";

/** The chip of the Items the strip names, after its Show. No batch id has this form. */
export const AWAY = "away";

/** The engine's merge lines (`follow::MERGED`, the cherry-pick's), whole lines. */
const MERGE_LINES: ReadonlySet<string> = new Set([linesJson.merged, linesJson.cherryPickMerged]);

/**
 * The start of the break the strip shows now: the one it shows already (`latched`, until Show or ✕), else the last
 * time the HUD was seen when that is an hour or more before `now`; null: no break. A page that never saw the HUD has
 * nothing to compare with.
 */
export function cameBack({ seenAt, latched, now }: { seenAt: number | null; latched: number | null; now: number }): number | null {
  if (latched !== null) {
    return latched;
  }
  return seenAt !== null && now - seenAt >= AWAY_AFTER_MS ? seenAt : null;
}

/** What happened while the user was away: the Items merged, the Items that ask the user, the Items that blocked. */
export type AwaySummary = { since: number; merged: ItemId[]; needsYou: ItemId[]; blocked: ItemId[] };

export type AwayFacts = {
  /** Each Item with its history (as `fromStore` lists it, or as the wire carries it). */
  items: readonly { id: ItemId; history?: AnyHistory }[];
  /** Each cell's word: a BLOCKED cell is blocked now. */
  cells: readonly { id: ItemId; label: string }[];
  /** The Questions, with their Item, when they were asked and whether they still wait. */
  questions: readonly { item: ItemId | null; askedAt: Timestamp; status: QuestionStatus }[];
};

/** The times of an Item's history lines in ms, with each line. */
function linesOf(history: AnyHistory | undefined): { ms: number; line: string }[] {
  if (history === undefined) {
    return [];
  }
  return Array.isArray(history)
    ? (history as readonly { at: Timestamp; line: string }[]).map(({ at, line }) => ({ ms: Date.parse(at), line }))
    : Object.entries(history).map(([ms, line]) => ({ ms: Number(ms), line }));
}

/**
 * What happened since `since` (ms), each Item once: a merge line since then; an open Question asked since then; a
 * BLOCKED cell whose history moved since then (it blocked while the user was away). Both are loose: an Item blocked
 * before the break counts when any line of it came after (a card move), and a Question with no Item (the setup card,
 * the usage card) is not counted, as Show could not filter the hive to it.
 */
export function awaySummary(since: number, { items, cells, questions }: AwayFacts): AwaySummary {
  const blockedNow = new Set(cells.filter((cell) => cell.label === "BLOCKED").map((cell) => cell.id));
  const merged = items.filter((item) => linesOf(item.history).some(({ ms, line }) => ms >= since && MERGE_LINES.has(line))).map((item) => item.id);
  const asking = new Set(
    questions.filter((question) => question.item !== null && (question.status === "open" || question.status === "waiting") && Date.parse(question.askedAt) >= since).map((question) => question.item as ItemId),
  );
  const needsYou = items.filter((item) => asking.has(item.id)).map((item) => item.id);
  const blocked = items.filter((item) => blockedNow.has(item.id) && linesOf(item.history).some(({ ms }) => ms >= since)).map((item) => item.id);
  return { since, merged, needsYou, blocked };
}

/** The Items the strip names, each once, in the summary's order. */
export function awayItems(summary: AwaySummary): ItemId[] {
  return [...new Set([...summary.merged, ...summary.needsYou, ...summary.blocked])];
}

/** Whether anything happened: a strip with nothing to say does not show. */
export function hasNews(summary: AwaySummary): boolean {
  return awayItems(summary).length > 0;
}

/** The strip's words (board 7.1): "since Fri 18:04", "2 merged", "1 needs you", "1 blocked". */
export function awayWords(summary: AwaySummary, now: number): { since: string; merged: string; needsYou: string; blocked: string } {
  return {
    since: `since ${historyTime(new Date(summary.since).toISOString(), now)}`,
    merged: `${summary.merged.length} merged`,
    needsYou: `${summary.needsYou.length} needs you`,
    blocked: `${summary.blocked.length} blocked`,
  };
}

/**
 * The chips with the away chip after Show (`ids`, the strip's Items), checked until another chip is: `All` and the
 * batch chips, then `while away · <n>`. Without an away filter, the chips as they are.
 */
export function awayChips(chips: readonly BatchChip[], ids: readonly ItemId[] | null): BatchChip[] {
  if (ids === null) {
    return [...chips];
  }
  const base = chips.length > 0 ? chips : [{ value: ALL, label: "All", short: "All", tone: "live" } as const];
  return [...base, { value: AWAY, label: `while away · ${ids.length}`, short: "away", tone: "live" }];
}

/** The cells the hive shows under `shown`: the away chip's are the strip's Items; any other chip's its own (`underChip`). */
export function underAway<C extends { id: ItemId; chip: ChipValue }>(cells: readonly C[], shown: ChipValue, ids: readonly ItemId[] | null): readonly C[] {
  if (shown !== AWAY || ids === null) {
    return underChip(cells, shown);
  }
  const wanted = new Set(ids);
  return cells.filter((cell) => wanted.has(cell.id));
}
