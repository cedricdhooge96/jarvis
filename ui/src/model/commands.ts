/* The Item panel's commands: when Stop the agent shows, and what the HUD shows of a command (Retry, Skip) once Jarvis took it. */
import type { ItemId } from "../protocol/generated/ItemId";
import { byTime } from "./question";
import type { HistoryEntry, StoredCommand, StoredItem } from "./types";

/**
 * The note Jarvis took the newest command for `item` with ("nothing to retry", "still no local clone of …"),
 * while it still speaks for the Item: none once a newer command came for it (pending, or taken with no note), and
 * none once a history line came after it was taken (the Item moved on).
 */
export function commandNote(item: ItemId, history: readonly HistoryEntry[], commands: readonly StoredCommand[]): string | null {
  const newest = commands
    .filter((command) => command.item === item)
    .map((command) => ({ ...command, at: command.createdAt }))
    .toSorted(byTime)
    .at(-1);
  if (!newest?.note || newest.doneAt === null) {
    return null;
  }
  const takenAt = Date.parse(newest.doneAt);
  return history.some((entry) => Date.parse(entry.at) > takenAt) ? null : newest.note;
}

/**
 * Whether the Item panel offers "Stop the agent" (board 6.6, spec §5.5, issue #132): its agent session may run. A working
 * agent: the engine stops it and blocks the Item "stopped by you", with Retry (P3 Task 5); a blocked agent waits already
 * and has Retry and Skip (board 5.14), so it has no Stop. A
 * `done` agent (its turn ended; its PR or its design went on) leaves its session idle but alive: the engine stops the
 * session and leaves the Item as it is, until the Item ends (a merge or a skip stops it). Not while its start is in
 * flight (Task 17 M10, the engine's `startInFlight`): no agent runs yet to stop.
 */
export function canStopAgent(item: Pick<StoredItem, "worker" | "startInFlight" | "class">): boolean {
  switch (item.worker?.state) {
    case "working":
      return item.startInFlight !== true;
    case "done":
      return item.class !== "done" && item.class !== "skipped";
    default:
      return false;
  }
}

/**
 * Whether the Item panel offers Retry: not while the Item's start is in flight (Task 17 M10, the engine's
 * `startInFlight`), which the engine refuses as "starting" (a retry never starts a second agent over a start on its way).
 */
export function canRetry(item: Pick<StoredItem, "startInFlight">): boolean {
  return item.startInFlight !== true;
}
