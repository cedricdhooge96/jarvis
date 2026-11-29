/*
 * The clean-up card (board 6.2, user-flow spec §5.6): what it shows of the facts a clean-up `choice` carries since
 * protocol 6 (`CleanUpFacts`). Rulings: 2-R4 (the first three lines show; "Show the files" unfolds the worktree's
 * folder and every line), 2-R5 (each file in plain words), 2-R17 (the head's right side is the step, "Clean up"),
 * 2-R20 (no free answer). The answers stay the Question's options, `Keep` and `Remove`, sent as written. A PR head
 * the engine could not read is a line of the evidence only: its words are shared through `fixtures/hud-lines.json`
 * (`headNotKnown`, pinned in `clean_up.rs`), and the box shows it where the commits line would be.
 */
import linesJson from "../../../fixtures/hud-lines.json" with { type: "json" };
import type { CleanUpFile } from "../protocol/generated/CleanUpFile";
import { ASK_WORDS } from "./ask";
import { counted, itemNumber } from "./mergeCard";
import type { StoredItem, StoredQuestion } from "./types";

export type CleanUpCard = {
  /** "QUESTION · #108 · gh-108"; "QUESTION · gh-108" with no Item. */
  head: string;
  /** "Clean up": the head's right side (R17). */
  step: string;
  /** The Question's text. */
  title: string;
  /** The first three lines of `all`: what the card shows folded. */
  shown: string[];
  /** Every file's line, then the commits line (or "the PR's head is not known"), then "and <n> more". */
  all: string[];
  /** The worktree's folder, as its host names it. */
  worktree: string;
};

/** How many lines the folded card shows (R4). */
const SHOWN = 3;

/** One file in plain words (R5): "orders/List.tsx · 14 lines", "scratch/notes.md · new file". */
function fileLine({ path, change, lines }: CleanUpFile): string {
  switch (change) {
    case "new":
      return `${path} · new file`;
    case "deleted":
      return `${path} · deleted`;
    case "renamed":
      return `${path} · renamed`;
    case "changed":
      // A binary file or a count that did not read has none.
      return `${path} · ${lines === null || lines === undefined ? "changed" : counted(lines, "line", "lines")}`;
    // A change from a newer engine: the path alone.
    default:
      return path;
  }
}

/** Null for a Question with no `cleanUp` block (an older engine's): it stays a plain card. */
export function cleanUpCard(question: StoredQuestion, item: StoredItem | undefined): CleanUpCard | null {
  if (question.kind !== "choice" || !question.cleanUp) {
    return null;
  }
  const facts = question.cleanUp;
  const all = [
    ...facts.files.map(fileLine),
    ...(facts.commits > 0 ? [`${counted(facts.commits, "commit", "commits")} not in the PR`] : []),
    ...(question.evidence.split("\n").includes(linesJson.headNotKnown) ? [linesJson.headNotKnown] : []),
    ...(facts.more > 0 ? [`and ${facts.more} more`] : []),
  ];
  const subject = item ? `${itemNumber(item.n)} · ` : "";
  return {
    head: `${ASK_WORDS.question} · ${subject}${facts.worker}`,
    step: "Clean up",
    title: question.question,
    shown: all.slice(0, SHOWN),
    all,
    worktree: facts.worktree,
  };
}
