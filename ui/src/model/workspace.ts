/**
 * The workspace as the HUD reads it (user-flow P3, boards 5.1 and 6.6): always on, never started. It owns the
 * workspace's facts the frame shows: the pause, the agents at work, the Items done today, the connected repositories,
 * a batch's board error and a batch that became done. Pure: no DOM, no I/O.
 */
import linesJson from "../../../fixtures/hud-lines.json" with { type: "json" };
import type { Batch } from "../protocol/generated/Batch";
import type { HudState } from "../protocol/generated/HudState";
import type { Item } from "../protocol/generated/Item";
import type { Workspace } from "../protocol/generated/Workspace";
import type { HistoryEntry } from "./types";

/** Whether the user paused the workspace (`workspace.paused`): no new starts until Resume. */
export function isPaused(workspace: Pick<Workspace, "paused"> | null | undefined): boolean {
  return Boolean(workspace?.paused);
}

/**
 * How many agents are at work now: the Items whose Worker works, but one whose step the pause holds (its `next` leads
 * with the engine's `paused: `, `fixtures/hud-lines.json`: a start or a fix round that waits for Resume runs no agent).
 * While paused, each one counted finishes its step.
 */
export function agentsAtWork(items: readonly Pick<Item, "worker" | "next">[]): number {
  return items.filter((item) => item.worker?.state === "working" && !item.next?.startsWith(linesJson.paused)).length;
}

/** The engine's merge lines (`follow::MERGED`, the cherry-pick's), whole lines, shared through `fixtures/hud-lines.json`. */
const MERGE_LINES: ReadonlySet<string> = new Set([linesJson.merged, linesJson.cherryPickMerged]);

/** An Item's history as the page meets it: listed by `fromStore`, or as the wire carries it (time in ms to its line). */
export type AnyHistory = readonly HistoryEntry[] | Readonly<Record<string, string>>;

/** Each line of `history` with its time in ms. */
function linesOf(history: AnyHistory): { ms: number; line: string }[] {
  return Array.isArray(history)
    ? (history as readonly HistoryEntry[]).map(({ at, line }) => ({ ms: Date.parse(at), line }))
    : Object.entries(history).map(([ms, line]) => ({ ms: Number(ms), line }));
}

/**
 * How many Items merged today (board 5.1's "done today"): each Item with a merge line in its history at or after the
 * viewer's local midnight of `now` (ms), counted once.
 */
export function doneToday(items: readonly { history?: AnyHistory }[], now: number): number {
  const midnight = new Date(now).setHours(0, 0, 0, 0);
  return items.filter((item) => linesOf(item.history ?? []).some(({ ms, line }) => MERGE_LINES.has(line) && ms >= midnight)).length;
}

/** Whether an agent lives (the engine's `item::has_live_worker`): a Worker that works or is blocked. */
export function hasLiveAgent(items: readonly Pick<Item, "worker">[]): boolean {
  return items.some((item) => item.worker?.state === "working" || item.worker?.state === "blocked");
}

/** The connected repositories (`HudState.repos`), in the order they were connected, then by name. */
export function connectedRepos(entries: HudState["repos"]): string[] {
  return Object.entries(entries ?? {})
    .flatMap(([repo, entry]) => (entry === undefined ? [] : [{ repo, at: Date.parse(entry.connectedAt) }]))
    .toSorted((left, right) => left.at - right.at || left.repo.localeCompare(right.repo))
    .map(({ repo }) => repo);
}

/** The batches of `workspace`, in the order they began. */
function batchesOf(workspace: Pick<Workspace, "batches"> | null | undefined): Batch[] {
  return Object.values(workspace?.batches ?? {}).filter((batch): batch is Batch => batch !== undefined);
}

/** Why a batch's source does not read now (3B-U4): the first booting or open batch's board error; null with none. */
export function boardErrorOf(workspace: Pick<Workspace, "batches"> | null | undefined): string | null {
  const live = batchesOf(workspace).filter((batch) => batch.state === "booting" || batch.state === "open");
  return live.find((batch) => batch.boardError)?.boardError ?? null;
}

/**
 * The names of the batches that became done from `before` to `after`: each batch `before` held in another state
 * that `after` holds done. A batch first seen done is no news, and a closed one is not done.
 */
export function batchesDone(before: Pick<Workspace, "batches"> | null | undefined, after: Pick<Workspace, "batches"> | null | undefined): string[] {
  const was = new Map(batchesOf(before).map((batch) => [batch.id, batch.state]));
  return batchesOf(after)
    .filter((batch) => batch.state === "done" && was.has(batch.id) && was.get(batch.id) !== "done")
    .map((batch) => batch.name);
}
