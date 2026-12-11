/**
 * A batch's report as the HUD shows it (board 6.3, D9 P3-F A): the engine's `BatchReport` (P3 Task 6) in the board's
 * words. Its head ("BATCH epic #40 · DONE", or "· ALL DONE FOR NOW" for a growing source's batch), how long it ran,
 * the three counts, the user's decisions, the agents, the usage (the five-hour peak and the week's rise), one row per
 * Item (its PR and, blocked, its reason, both the engine's; the cell its Worker ran on, marked above the limit, issue #107) or, with none, "Nothing to do" (final review M5), what was
 * left behind, and the same as plain text for Copy as text.
 * Pure: no DOM, no I/O.
 */
import type { BatchReport } from "../protocol/generated/BatchReport";
import type { ByHand } from "../protocol/generated/ByHand";
import type { BatchState } from "../protocol/generated/BatchState";
import type { ClassLabels } from "../protocol/generated/ClassLabels";
import { tierWords } from "./tiers";
import type { ItemId } from "../protocol/generated/ItemId";
import type { ReportOutcome } from "../protocol/generated/ReportOutcome";
import type { ReportRow } from "../protocol/generated/ReportRow";
import { STEPS } from "./strip";
import { historyTime } from "./time";

/**
 * A count of the report's three (board 6.3): its number, its outcome's word (`outcomeWord`) and its tone (merged a
 * success, skipped idle, blocked a danger; closed idle and done without a PR a success, each only when there is one).
 */
export type Tally = { count: number; word: string; tone: "success" | "idle" | "danger" };

/** An outcome in the report's words: its own name, but the ones of two words (`noPr` "no PR", issue #90). */
export function outcomeWord(outcome: ReportOutcome): string {
  return OUTCOME_WORDS[outcome];
}

const OUTCOME_WORDS: Record<ReportOutcome, string> = {
  merged: "merged",
  skipped: "skipped",
  blocked: "blocked",
  closed: "closed",
  noPr: "no PR",
  approved: "approved",
  changesAsked: "changes asked",
  commented: "commented",
  takenOver: "taken over",
};

/**
 * One Item's row: its number, its title, its PR's link (none without a PR), what it came to and, blocked, why; done
 * without a PR (issue #90), why it needed no code and each write its Worker reported.
 */
export type ReportRowView = {
  item: ItemId;
  name: string;
  title: string;
  /** Its PR's words and page, the engine's. */
  pr: { label: string; url: string } | null;
  outcome: ReportOutcome;
  reason: string | null;
  /** Each write of an Item done without a PR (an issue it filed, by its URL); empty for the others. */
  writes: readonly string[];
  /** The cell its Worker last ran on in the provider's words ("sonnet, high", issue #107); null for an Item that never started. */
  ranOn: string | null;
  /** Whether that cell is above its repository's ceiling (the engine's mark). */
  aboveLimit: boolean;
  /** Its agent sessions' tokens and each step's (issue #96), "1.2k tokens: 5 Plan 300 · 7 Implement, tests first 900"; null when none was read. */
  tokens: string | null;
};

/**
 * One step a person did by hand (issue #154): the Item's number, what was done and when (the engine's words, the viewer's
 * clock), and its row of the RCA table to copy.
 */
export type ByHandRowView = {
  item: ItemId;
  name: string;
  what: string;
  when: string;
  /** `| ? | <step> | <Item> | ? | ? |`: root cause and fix are left for the person (`rcaRow`). */
  rca: string;
};

export type ReportView = {
  batch: string;
  title: string;
  took: string;
  tallies: Tally[];
  you: string;
  agents: string;
  /** The usage peaks; null when no window was read. */
  usage: string | null;
  /** The tokens of every Item's agent sessions (issue #96); null when none was read. */
  tokens: string | null;
  rows: ReportRowView[];
  /** The steps a person did outside the flow, oldest first (issue #154); empty: every step ran in the flow. */
  byHand: ByHandRowView[];
  /** What an empty report says (final review M5: a list or an epic with no Item of its own ends at once); null with rows. */
  nothing: string | null;
  /** Nothing left behind is a success; a kept worktree waits on the user. */
  leftBehind: { tone: "success" | "attention"; text: string };
};

/** The RCA table's columns (issue #154, the table of the issue that logs the manual steps of a run). */
export const RCA_HEAD = "| # | Manual step | Items | Root cause | Fix / prevention |";

/** A table cell's words: one line, a pipe escaped. */
function cellWords(text: string): string {
  return text.replace(/\s+/g, " ").replace(/\|/g, "\\|").trim();
}

/**
 * A step by hand as a row of the RCA table (`RCA_HEAD`): the number, the root cause and the fix are left as `?`, for the
 * person to fill in; the step reads what was done and when, the Item is its number.
 */
export function rcaRow({ what, when, number }: { what: string; when: string; number: string }): string {
  return `| ? | ${cellWords(`${what} (${when})`)} | ${cellWords(number)} | ? | ? |`;
}

/** The "Done by hand" line of a report with no such step (issue #154). */
export const BY_HAND_NOTHING = "Done by hand: nothing. Every step ran in the flow.";

/** An empty report's line (final review M5). */
export const NOTHING_TO_DO = "Nothing to do: the source has no Item of its own.";

/** What the report reads of an Item the HUD holds: its number (the row's name). */
export type ReportItem = { n: number | string };

const MINUTE = 60;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/** `n` and its word, the word's plural past one: "1 start", "9 starts". */
function counted(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** A duration in the board's words: "under 1 min", "6 min", "5 h 12 min", "2 days 3 h" (the smaller part left out at 0). */
export function durationWords(secs: number): string {
  if (secs >= DAY) {
    const hours = Math.floor((secs % DAY) / HOUR);
    return `${counted(Math.floor(secs / DAY), "day")}${hours > 0 ? ` ${hours} h` : ""}`;
  }
  if (secs >= HOUR) {
    const minutes = Math.floor((secs % HOUR) / MINUTE);
    return `${Math.floor(secs / HOUR)} h${minutes > 0 ? ` ${minutes} min` : ""}`;
  }
  return secs >= MINUTE ? `${Math.floor(secs / MINUTE)} min` : "under 1 min";
}

/** Board 6.3's You line: how often the user decided, in what, and the median wait. */
function youWords({ decisions }: BatchReport): string {
  const { starts, plans, qa, merges, medianWaitSecs } = decisions;
  const total = starts + plans + qa + merges;
  if (total === 0) {
    return "You decided nothing.";
  }
  const parts = [
    [starts, counted(starts, "start")],
    [plans, counted(plans, "plan")],
    [qa, counted(qa, "QA round")],
    [merges, counted(merges, "merge")],
  ]
    .filter(([n]) => n !== 0)
    .map(([, words]) => words);
  const wait = medianWaitSecs === null ? "" : ` Median wait for you: ${durationWords(medianWaitSecs)}.`;
  return `You decided ${counted(total, "time")}: ${parts.join(", ")}.${wait}`;
}

/** Board 6.3's Usage line ("5h window peak 71 %, week +18 %"): the five-hour window's peak and the week's rise while the batch ran; null: none read. */
function usageWords({ usage }: BatchReport): string | null {
  const parts = [
    usage?.fiveHour == null ? null : `5h window peak ${usage.fiveHour} %`,
    usage?.weekRise == null ? null : `week +${usage.weekRise} %`,
  ].filter((part): part is string => part !== null);
  return parts.length === 0 ? null : `${parts.join(", ")}.`;
}

/** A token count in short words: "950", "12.3k", "1.2M". */
export function tokenWords(tokens: number): string {
  if (tokens >= 1_000_000) {
    return `${Math.round(tokens / 100_000) / 10}M`;
  }
  return tokens >= 1000 ? `${Math.round(tokens / 100) / 10}k` : `${tokens}`;
}

/** A row's tokens (issue #96): the total, then each step's by its number and name; null with none. */
function rowTokens({ tokens, steps }: ReportRow): string | null {
  if (tokens === 0) {
    return null;
  }
  const each = steps.map(({ step, tokens: used }) => `${STEPS[step].number} ${STEPS[step].name} ${tokenWords(used)}`);
  return `${tokenWords(tokens)} tokens${each.length === 0 ? "" : `: ${each.join(" · ")}`}`;
}

/** The report's head words: DONE, or ALL DONE FOR NOW while the batch is still open (a growing source, P3 Task 6). */
function stateWord(state: BatchState): string {
  return state === "open" || state === "booting" ? "ALL DONE FOR NOW" : "DONE";
}

/** The words of a row's cell (issue #107): "ran on sonnet, high", and "above the limit" when the engine marked it. */
export function ranOnWords(row: Pick<ReportRowView, "ranOn" | "aboveLimit">): string[] {
  return row.ranOn === null ? [] : [`ran on ${row.ranOn}`, ...(row.aboveLimit ? ["above the limit"] : [])];
}

/**
 * `report` of batch `batch` in the board's words, its rows read with the Items the HUD holds (`items`) and each cell in
 * the provider's words (`classes`, the snapshot's; none: the cell as the engine wrote it).
 */
export function reportView(report: BatchReport, batch: { name: string; state: BatchState }, items: ReadonlyMap<ItemId, ReportItem>, classes: ClassLabels | null = null, now: number = Date.now()): ReportView {
  const rows = report.items.map((row): ReportRowView => {
    const item = items.get(row.item);
    return {
      item: row.item,
      name: `#${item?.n ?? row.item.split("-").at(-1) ?? row.item}`,
      title: row.title,
      pr: row.pr === null ? null : { label: `PR #${row.pr.number}`, url: row.pr.url },
      outcome: row.outcome,
      reason: row.outcome === "blocked" || row.outcome === "noPr" ? row.reason : null,
      writes: row.outcome === "noPr" ? row.writes : [],
      ranOn: row.ranOn === null ? null : tierWords(row.ranOn, classes),
      aboveLimit: row.aboveLimit,
      tokens: rowTokens(row),
    };
  });
  const byHand = report.byHand.map((step: ByHand): ByHandRowView => {
    const number = String(items.get(step.item)?.n ?? step.item.split("-").at(-1) ?? step.item);
    const when = historyTime(step.at, now);
    return { item: step.item, name: `#${number}`, what: step.what, when, rca: rcaRow({ what: step.what, when, number }) };
  });
  // Issue #107: the batch's check, the rows whose Worker ran above the limit, named only when there is one.
  const above = report.aboveLimit > 0 ? `, ${report.aboveLimit} above the limit` : "";
  return {
    batch: report.batch,
    title: `BATCH ${batch.name} · ${stateWord(batch.state)}`,
    took: durationWords(report.tookSecs),
    tallies: [
      { count: report.merged, word: "merged", tone: "success" },
      { count: report.skipped, word: "skipped", tone: "idle" },
      { count: report.blocked, word: "blocked", tone: "danger" },
      // Board 6.3 draws three; an Item someone else closed (Ruling R41) adds its count only when there is one.
      ...(report.closed > 0 ? [{ count: report.closed, word: "closed" as const, tone: "idle" as const }] : []),
      // Issue #90: an Item done without a PR (a result that is not code) adds its count only when there is one.
      ...(report.noPr > 0 ? [{ count: report.noPr, word: outcomeWord("noPr"), tone: "success" as const }] : []),
    ],
    you: youWords(report),
    agents: `${counted(report.sessions, "session")}, ${counted(report.escalations, "escalation")}${above}.`,
    usage: usageWords(report),
    tokens: report.tokens === 0 ? null : `${tokenWords(report.tokens)} tokens in the agent sessions.`,
    rows,
    byHand,
    nothing: rows.length === 0 ? NOTHING_TO_DO : null,
    leftBehind:
      report.leftBehind.length === 0
        ? { tone: "success", text: "Left behind: nothing. All worktrees and branches removed." }
        : { tone: "attention", text: `Left behind: ${report.leftBehind.join(", ")}.` },
  };
}

/** The report as plain lines, for Copy as text: the head, the counts, the facts, a line per Item, and what was left behind. */
export function reportText(view: ReportView): string {
  return [
    `${view.title} · ${view.took}`,
    view.tallies.map(({ count, word }) => `${count} ${word}`).join(" · "),
    view.you,
    `Agents: ${view.agents}`,
    ...(view.usage === null ? [] : [`Usage: ${view.usage}`]),
    ...(view.tokens === null ? [] : [`Tokens: ${view.tokens}`]),
    ...(view.nothing === null ? [] : [view.nothing]),
    ...view.rows.map((row) =>
      [`${row.name} ${row.title}`, ...(row.pr ? [row.pr.label] : []), outcomeWord(row.outcome), ...(row.reason ? [row.reason] : []), ...row.writes, ...ranOnWords(row), ...(row.tokens ? [row.tokens] : [])].join(" · "),
    ),
    ...(view.byHand.length === 0 ? [BY_HAND_NOTHING] : [`Done by hand (${view.byHand.length}):`, ...view.byHand.map((step) => `${step.name} ${step.what} · ${step.when}`)]),
    view.leftBehind.text,
  ].join("\n");
}
