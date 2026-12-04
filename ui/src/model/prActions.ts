/*
 * A PR Item's actions in its panel (issue #128): Read the PR again, Merge, and the newest read of the PR. The engine
 * decides both (`pr_actions.rs`): the HUD offers Merge only where the engine takes it.
 */
import { gateWordsOf } from "./prMove";
import { historyTime } from "./time";
import type { PrReadView } from "../protocol/generated/PrReadView";
import type { StoredItem } from "./types";

/**
 * Whether the panel offers Merge: an in-review (or cherry-pick) Item whose PR GitHub reads approved, with no conflict and
 * its checks passed (the app's merge rule, `pr_actions::may_merge`). The engine merges at the head it last read, by the
 * MERGE? card's "Merge now" rule.
 */
export function canMerge(item: Pick<StoredItem, "class" | "pr">): boolean {
  if (!item.pr || (item.class !== "in-review" && item.class !== "cherry-pick")) {
    return false;
  }
  const [merge, checks] = gateWordsOf(item.pr);
  return item.pr.review === "APPROVED" && merge === "ok" && checks === "ok";
}

/** The newest read of an Item's PR, in the panel's words: when, and its error. */
export type PrReadLine = { text: string; failed: boolean };

/**
 * "PR read at 14:05", or "PR read failed at 14:05: <GitHub's words>"; "PR not read yet" before the first read of this
 * engine (`itemViews[id].prRead`).
 */
export function prReadLine(read: PrReadView | undefined, now: number): PrReadLine {
  if (!read) {
    return { text: "PR not read yet", failed: false };
  }
  const at = historyTime(read.at, now);
  return read.error ? { text: `PR read failed at ${at}: ${read.error}`, failed: true } : { text: `PR read at ${at}`, failed: false };
}
