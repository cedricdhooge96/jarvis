/*
 * The usage limit's hold (issue #132): while a usage window reads 100 % and has not reset, the engine starts nothing
 * and a Worker cut at the limit waits for the reset (issue #78). The header says so: PAUSED · USAGE LIMIT until <time>.
 * It is derived from the usage reading on the snapshot (`workspace.usage`), never stored, so it needs no protocol
 * number: PR #145 rejected a stored paused state for that reason. It is not the user's pause (`isPaused`, whose
 * Resume button the user presses): the limit ends by itself at the reset.
 */
import type { Timestamp } from "../protocol/generated/Timestamp";
import type { UsageSnapshot } from "./hud";
import { isObject } from "./json";
import { historyTime } from "./time";

/** The usage limit holds work: which window is spent and when work goes on again. */
export type UsageLimitHold = { window: "5h" | "7d"; until: Timestamp };

const WINDOWS = [
  ["5h", "fiveHour"],
  ["7d", "sevenDay"],
] as const;

/**
 * The hold the usage reading puts on work at `now` (ms), or null. A window holds from 100 % until its reset; with both
 * spent, work goes on after the later reset.
 */
export function usageLimitHold(usage: UsageSnapshot | null | undefined, now: number): UsageLimitHold | null {
  if (!isObject(usage)) {
    return null;
  }
  let hold: UsageLimitHold | null = null;
  for (const [window, field] of WINDOWS) {
    const reading = usage[field];
    if (!isObject(reading) || !(reading.usedPercentage >= 100)) {
      continue;
    }
    const resets = Date.parse(reading.resetsAt);
    if (resets > now && (hold === null || resets > Date.parse(hold.until))) {
      hold = { window, until: reading.resetsAt };
    }
  }
  return hold;
}

/** The hold with the header's state word: "PAUSED · USAGE LIMIT until 23:00", the weekday first when the reset is not today. */
export type UsageLimitView = UsageLimitHold & { word: string };

/** `usageLimitHold` with its state word, as the view model carries it; null while the limit holds nothing. */
export function usageLimitOf(usage: UsageSnapshot | null | undefined, now: number): UsageLimitView | null {
  const hold = usageLimitHold(usage, now);
  return hold === null ? null : { ...hold, word: `PAUSED · USAGE LIMIT until ${historyTime(hold.until, now)}` };
}
