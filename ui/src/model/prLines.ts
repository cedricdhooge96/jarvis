/*
 * The PR view's four lines (board 6.4, Ruling 2-R19): Conflicts, Checks, Review and Design, each a check row worded
 * from today's gate words. No check count: the wire carries none. A word the HUD does not know reads as itself.
 * While Jarvis runs the checks (user-flow P1 Task 13) the Checks line says so. Under them, the PR's fix rounds.
 */
import type { FixRound } from "../protocol/generated/FixRound";
import type { RoundCause } from "../protocol/generated/RoundCause";
import type { CheckMark, CheckRow } from "./mergeCard";
import { gateWordsOf, reviewIsNotAsked } from "./prMove";
import { runsTheChecks } from "./step";
import type { StoredItem } from "./types";

type Line = { mark: CheckMark; value: string };

/** Each gate's label and its known words. `na` is in none: it is the same `off` line on every gate but Design. */
const GATES: readonly { label: string; words: Readonly<Record<string, Line>>; off: string }[] = [
  {
    label: "Conflicts",
    words: {
      ok: { mark: "ok", value: "none with the default branch" },
      conflict: { mark: "bad", value: "conflicts with the default branch" },
    },
    off: "not read yet",
  },
  {
    label: "Checks",
    words: {
      ok: { mark: "ok", value: "all green" },
      run: { mark: "run", value: "checks run" },
      red: { mark: "bad", value: "a check failed" },
    },
    off: "not read yet",
  },
  {
    label: "Review",
    words: {
      ok: { mark: "ok", value: "approved" },
      changes: { mark: "bad", value: "changes requested" },
      stale: { mark: "wait", value: "the approval is of an older head" },
    },
    off: "not read yet",
  },
  {
    label: "Design",
    words: {
      ok: { mark: "ok", value: "matches the design" },
      differs: { mark: "bad", value: "differs from the design" },
      run: { mark: "run", value: "the design check runs" },
    },
    off: "off in this flow",
  },
];

/**
 * One gate's word as the PR holds it: a word as itself (a word the HUD does not know too), an older Item's boolean,
 * `pass` or null as `gateWordsOf` reads it.
 */
function wordAt(gates: unknown, index: number, pr: { gates?: unknown }): string {
  const raw: unknown = Array.isArray(gates) ? gates[index] : undefined;
  return typeof raw === "string" && raw !== "pass" ? raw : (gateWordsOf(pr)[index] ?? "na");
}

/** Whom a waiting review waits for: the PR wait's `who`, else "a reviewer". */
function reviewer(pr: NonNullable<StoredItem["pr"]>): string {
  const who = pr.wait?.who;
  return typeof who === "string" && who !== "" ? who : "a reviewer";
}

/** The Review line while the Setup's Reviewers is None (issue #141): the gate is off, nobody is asked. */
const NO_REVIEWER_ASKED = "no reviewer is asked";

/** The Checks line while Jarvis runs the checks on the PR's fix round (user-flow P1 Task 13), whatever the gate says. */
const JARVIS_RUNS_THE_CHECKS: CheckRow = { mark: "run", label: "Checks", value: "Jarvis runs the checks" };

/** The four lines of an Item's PR, in the gates' order; none without a PR. */
export function prLines(item: Pick<StoredItem, "pr"> & Partial<Pick<StoredItem, "step" | "next">>): CheckRow[] {
  const { pr } = item;
  if (!pr) {
    return [];
  }
  const running = runsTheChecks(item);
  const gateWords = GATES.map((_, index) => wordAt(pr.gates, index, pr));
  return GATES.map(({ label, words, off }, index) => {
    if (running && label === "Checks") {
      return JARVIS_RUNS_THE_CHECKS;
    }
    const word = gateWords[index] ?? "na";
    if (word === "na") {
      // Issue #141: the gates beside it are read, so the Review gate is off because no reviewer is asked.
      return { mark: "off", label, value: label === "Review" && reviewIsNotAsked(gateWords) ? NO_REVIEWER_ASKED : off };
    }
    if (label === "Review" && word === "wait") {
      return { mark: "wait", label, value: `waits for ${reviewer(pr)}` };
    }
    const line = Object.hasOwn(words, word) ? words[word] : undefined;
    return { label, ...(line ?? { mark: "wait", value: word }) };
  });
}

/** What sent a PR back to its Worker, in board 6.4's words; `by` names the reviewer, or the check when it has one. */
const CAUSES: Record<RoundCause, (by: string | null) => string> = {
  review: (by) => (by ? `review comment by ${by}` : "review comment"),
  checks: (by) => (by ? `check ${by} failed` : "a check failed"),
  conflict: () => "conflict with the default branch",
  design: () => "differs from the design",
  reviewer: (by) => (by ? `review findings of ${by}` : "review findings"),
};

/** The head a round's push made, as board 6.4 shows it: its first 7 characters. */
const HEAD_LENGTH = 7;

/** One round's line: "round <n>: <cause> → fixed @ <head7>"; a round not yet pushed names no head. */
function roundLine(round: FixRound): string {
  const cause = CAUSES[round.cause]?.(round.by) ?? round.cause;
  const fixed = round.head ? ` → fixed @ ${round.head.slice(0, HEAD_LENGTH)}` : "";
  return `round ${round.n}: ${cause}${fixed}`;
}

/**
 * The PR view's fix rounds (board 6.4): the chip's words by the next move ("2 fix rounds", Decision D9 U1 B), the
 * list's label "Fix rounds · <n>" and one line a round, oldest first.
 */
export type FixRounds = { count: string; label: string; lines: string[] };

/** An Item's PR's fix rounds; null without a PR or a round. */
export function fixRounds(item: Pick<StoredItem, "pr">): FixRounds | null {
  const rounds = item.pr?.rounds ?? [];
  if (rounds.length === 0) {
    return null;
  }
  const count = `${rounds.length} fix round${rounds.length === 1 ? "" : "s"}`;
  return { count, label: `Fix rounds · ${rounds.length}`, lines: rounds.map(roundLine) };
}
