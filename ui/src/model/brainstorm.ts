/*
 * The Brainstorm flow's cards (user-flow P4, board 5.7, spec §6.3): the agent asks one question at a time (a `choice`
 * with a recommended option and a free answer), lays out two or three approaches (a `choice` whose `notes` hold each
 * name's note, Ruling R19 of the ledger), and writes a short design the user approves (the DESIGN card: Goal,
 * Approach, Parts, Not doing, Open points). The engine names the next steps an approval starts (`next`, R15): Approve
 * shows them and writes nothing, and the pick is the one answer the card sends; Change… sends the user's words back to
 * the agent. Once a part has its issue (`made`, R27), the card takes no change and no Start a Feature flow (R26, R27): only
 * Make issues for the rest, or Stop the Item.
 * The session's cards take no clarify (R17). This file owns those words and answers. Pure: no DOM, no I/O.
 */
import type { FlowView } from "../protocol/generated/FlowView";
import type { Item } from "../protocol/generated/Item";
import { ASK_WORDS } from "./ask";
import { GITHUB_REPO, issueUrl } from "./items";
import { itemNumber } from "./mergeCard";
import type { StoredQuestion } from "./types";

export type DesignQuestion = Extract<StoredQuestion, { kind: "design" }>;

/** The line under each Brainstorm question (board 5.7). */
export const ONE_AT_A_TIME = "One question at a time.";

/** The field whose lines are the parts, parallel to `made`. */
const PARTS = "Parts";

/** The engine's next step that makes one issue per part, its button's words (board 5.7), and the rest's after a partial write. */
const MAKE_ISSUES = "Make issues";
const MAKE_ISSUES_WORDS = "Make issues from this";
const MAKE_THE_REST_WORDS = "Make the rest of the issues";

/** Whether `flow` is of the brainstorm kind (the built-in Brainstorm, or a user's copy of it, D24). */
export function isBrainstorm(flow: Pick<FlowView, "kind"> | null): boolean {
  return flow?.kind === "brainstorm";
}

/**
 * Whether `question` is a Brainstorm session's question or approaches card: a `choice` the session asked (its evidence
 * names the `gh-<n>-brainstorm` worker, as the engine's `is_session_choice` reads it). The engine refuses a clarify on it.
 */
export function isSessionChoice(question: { kind: string; evidence?: unknown }): boolean {
  return question.kind === "choice" && typeof question.evidence === "string" && /^asked by worker \S+-brainstorm$/.test(question.evidence);
}

/** An issue made from a part: its number, and its link on a GitHub repository (null elsewhere). */
export type MadeIssue = { number: number; url: string | null };

/** One line of a field; a part's line carries its issue once made. */
export type DesignLine = { text: string; made: MadeIssue | null };

/** A field of the design: its name and its text, a line each (Parts holds one entry per line). */
export type DesignField = { label: string; lines: DesignLine[] };

/** One button of the DESIGN card's next steps: its words and the answer it sends, one string of the Question's `next`. */
export type DesignStep = { words: string; answer: string };

export type DesignView = {
  /** "DESIGN · #21 · flow Brainstorm". */
  head: string;
  /** "about 110 words", the head's right side (board 5.7). */
  words: string;
  /** The Item's title; "Approve this design?" with no Item. */
  title: string;
  fields: DesignField[];
  /** The next steps an approval starts, in the engine's order. */
  next: DesignStep[];
  /** How many parts have their issue (`made`): with one or more the card takes no change and no Feature flow (R26, R27). */
  partsMade: number;
};

/** The DESIGN card of `question` about `item`, whose flow the snapshot names `flowName`. */
export function designCard(question: DesignQuestion, item: (Pick<Item, "n" | "title"> & Partial<Pick<Item, "repo">>) | undefined, flowName: string): DesignView {
  const subject = item ? `${itemNumber(item.n)} · ` : "";
  const partsMade = question.made.filter((made) => made !== null).length;
  const linked = item?.repo !== undefined && GITHUB_REPO.test(item.repo) ? item.repo : null;
  const madeAt = (at: number): MadeIssue | null => {
    const made = question.made[at] ?? null;
    return made === null ? null : { number: made, url: linked === null ? null : issueUrl(linked, made) };
  };
  const steps = partsMade > 0 ? question.next.filter((step) => step === MAKE_ISSUES) : question.next;
  return {
    head: `${ASK_WORDS.design} · ${subject}flow ${flowName}`,
    words: `about ${question.words} words`,
    title: item?.title ?? "Approve this design?",
    fields: question.fields.map(([label, text]) => ({
      label,
      lines: text
        .split("\n")
        .filter((line) => line.trim() !== "")
        .map((line, at) => ({ text: line, made: label === PARTS ? madeAt(at) : null })),
    })),
    next: steps.map((step) => ({ words: step === MAKE_ISSUES ? (partsMade > 0 ? MAKE_THE_REST_WORDS : MAKE_ISSUES_WORDS) : step, answer: step })),
    partsMade,
  };
}

/** What the card says once a part has its issue (R26, the engine's own words). */
export function partsMadeNote(made: number): string {
  return `${made} ${made === 1 ? "issue is" : "issues are"} made from this design: make the rest, or stop the Item.`;
}

/** What a closed DESIGN card says of the user's answer `answer`, its next steps `next`; null with none. */
export function designAnswered(answer: string | null | undefined, next: readonly string[]): string | null {
  if (answer === null || answer === undefined) {
    return null;
  }
  if (answer === MAKE_ISSUES) {
    return "You approved it and made issues from it";
  }
  if (next.includes(answer)) {
    return `You approved it: ${answer}`;
  }
  return `You asked for a change: ${answer}`;
}
