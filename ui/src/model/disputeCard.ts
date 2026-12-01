/*
 * The dispute card (issue #31): what it shows of the facts a `choice` carries since protocol 23 (`DisputeFacts`): the
 * review finding the worker disputes (its severity, file and line, the reviewer's words and who found it) and the
 * worker's reason with its evidence. The answers stay the Question's options, sent as written ("Worker is right: drop
 * this finding", "Reviewer is right: apply it", each over its example, `notes`), or the user's own words, which go to
 * the worker and to the next review. A dispute card takes no "I need to clarify": the engine refuses it.
 */
import type { Severity } from "../protocol/generated/Severity";
import type { StoredQuestion } from "./types";

/** A severity's word, as the engine's finding lines write it. */
const SEVERITY_WORDS: Record<Severity, string> = { critical: "Critical", important: "Important", minor: "Minor" };

export type DisputeCard = {
  /** The finding's head, in the mono face: "Important · CHANGELOG.md:12". */
  finding: string;
  /** What the reviewer says is wrong. */
  says: string;
  /** Who found it, "claude, codex"; null when the engine named none. */
  foundBy: string | null;
  /** The worker's reason, with its evidence. */
  reason: string;
};

/** Null for any Question but a dispute card (a `choice` with its `dispute` facts). */
export function disputeCard(question: StoredQuestion): DisputeCard | null {
  if (question.kind !== "choice" || !question.dispute) {
    return null;
  }
  const facts = question.dispute;
  return {
    // A severity from a newer engine: its own word.
    finding: `${SEVERITY_WORDS[facts.severity] ?? String(facts.severity)} · ${facts.place}`,
    says: facts.finding,
    foundBy: facts.reviewers.length > 0 ? facts.reviewers.join(", ") : null,
    reason: facts.reason,
  };
}

/** Whether `question` is a dispute card. */
export function isDisputeCard(question: Pick<StoredQuestion, "kind"> & { dispute?: unknown }): boolean {
  return question.kind === "choice" && Boolean(question.dispute);
}
