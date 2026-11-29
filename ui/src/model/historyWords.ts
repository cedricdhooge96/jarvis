/*
 * The history's words (board 6.2, Ruling 2-R6): the engine's after-merge lines in the board's words, each with its
 * mark. The engine's lines stay as they are (its restart rules read them); their leads are shared through
 * `fixtures/hud-lines.json`, which `pr_merge.rs`, `clean_up.rs` and `follow.rs` pin. Any other line reads as written.
 */
import linesJson from "../../../fixtures/hud-lines.json" with { type: "json" };
import type { HistoryLine } from "./messages";
import type { StoredItem } from "./types";

/** A history line's mark: it went through, it failed, or none. The view picks the sign and the colour. */
export type HistoryMark = "ok" | "bad" | null;

const { merged, movedTo, closedIssue, cleanedUp, couldNot } = linesJson;

/** The words after `lead`, or null when `line` does not start with it. */
function after(line: string, lead: string): string | null {
  return line.startsWith(lead) ? line.slice(lead.length) : null;
}

/** `line` as the history shows it: "merged" reads "merged PR #120", "closed #206" reads "issue #206 closed", … */
export function historyWords(line: string, item: Pick<StoredItem, "pr" | "worker">): { mark: HistoryMark; text: string } {
  if (line === merged) {
    return { mark: "ok", text: item.pr ? `merged PR #${item.pr.number}` : merged };
  }
  // A failed step of any kind: before the leads below, which a failure never starts with.
  if (line.startsWith(couldNot)) {
    return { mark: "bad", text: line };
  }
  const card = after(line, movedTo);
  if (card !== null) {
    return { mark: "ok", text: `card moved to ${card}` };
  }
  const issue = after(line, closedIssue);
  if (issue !== null) {
    return { mark: "ok", text: `issue #${issue} closed` };
  }
  const worker = after(line, cleanedUp);
  if (worker !== null) {
    const host = item.worker?.host;
    return { mark: "ok", text: `removed the worktree and the branch ${worker}${host ? ` on ${host}` : ""}` };
  }
  // "kept the worktree of <name>" (`keptTheWorktree`) reads as written, with no mark, as any other line.
  return { mark: null, text: line };
}

/** An Item's history lines in the board's words, each with its mark; the user's messages stay as written. */
export function inHistoryWords(lines: readonly HistoryLine[], item: Pick<StoredItem, "pr" | "worker">): HistoryLine[] {
  return lines.map((entry) => {
    if (entry.message) {
      return entry;
    }
    const { mark, text } = historyWords(entry.line, item);
    return { ...entry, line: text, mark };
  });
}
