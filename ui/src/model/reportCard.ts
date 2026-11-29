/*
 * The REPORT card (user-flow P4, board 5.6, spec §6.3): the end of a Research flow. The agent investigated and wrote no
 * code; the card shows its question, findings, evidence and next steps, and the user makes issues of the ticked next
 * steps, posts the report as a comment on the Item's issue (spec §10 rule 12: only with an issue; else Copy as text),
 * or closes it (Done). The engine sends the report's `text` (what is shown before the Yes, posted and copied: Ruling
 * R18 of the ledger; the preview hides its marker lines, R28), each next step's issue once made (`made`) and whether the report is posted (`posted`, R23); it
 * asks the card again under the same id after each write. This file owns the card's words, the answers the engine
 * takes and which of them are used up. Pure: no DOM, no I/O.
 */
import type { Item } from "../protocol/generated/Item";
import { ASK_WORDS } from "./ask";
import { GITHUB_REPO, issueUrl } from "./items";
import { itemNumber } from "./mergeCard";
import type { StoredQuestion } from "./types";

export type ReportQuestion = Extract<StoredQuestion, { kind: "report" }>;

/** The answers the engine takes on a REPORT card: Make issues goes with the ticked steps (`ticked`, from 0). */
export const REPORT_ANSWERS = { makeIssues: "Make issues", post: "Post as a comment", done: "Done" } as const;

/** What the card says when the agent found nothing (board 5.6's FAILS): its evidence is then what it checked. */
const NOTHING_FOUND = "The agent found nothing.";

/** One next step: its place in `next` (from 0, the answer's `ticked`), its words, and its issue once made (a link only on a GitHub repository). */
export type NextStep = { at: number; step: string; made: { number: number; url: string | null } | null };

export type ReportView = {
  /** "REPORT · #15 · flow Research": the word, the Item and its flow, as the plan card's head (boards 5.4, 5.6). */
  head: string;
  /** The Item's title; the question with no Item. */
  title: string;
  question: string;
  findings: string[];
  /** The line in place of the findings when there are none; null with findings. */
  nothingFound: string | null;
  /** The evidence, a line each in mono; with no findings it is what the agent checked. */
  evidence: { label: "Evidence" | "What it checked"; lines: string[] };
  next: NextStep[];
  /** The places of the next steps not made yet: the ones Make issues may tick. */
  open: number[];
  /** How the report leaves the HUD: a comment on the Item's issue, or the clipboard (spec §10 rule 12). */
  share: "comment" | "copy";
  /** The report is on the Item's issue: Post as a comment is used up. */
  posted: boolean;
  /** The engine's text: posted and copied as it is. */
  text: string;
  /** What the card shows before the Yes: the text without the engine's marker lines (Ruling R28). */
  preview: string;
};

/** A line that is only one of the engine's markers, `<!-- jarvis: … -->`: for the engine, not the reader. */
const MARKER_LINE = /^\s*<!-- jarvis:.*-->\s*$/;

/** The comment as the card shows it before the Yes: `text` without its marker lines and the blank lines they leave at the end (R28). */
export function commentPreview(text: string): string {
  return text
    .split("\n")
    .filter((line) => !MARKER_LINE.test(line))
    .join("\n")
    .trimEnd();
}

/** Whether `item` has an issue to comment on: an issue number on its repository, or a tracker's URL (a request-born Item has neither). */
export function hasIssue(item: Pick<Item, "n" | "url">): boolean {
  return typeof item.n === "number" || (typeof item.url === "string" && item.url !== "");
}

/** The card of `question` about `item`, whose flow the snapshot names `flowName`. */
export function reportCard(question: ReportQuestion, item: Pick<Item, "n" | "url" | "title" | "repo"> | undefined, flowName: string): ReportView {
  const found = question.findings.length > 0;
  const subject = item ? `${itemNumber(item.n)} · ` : "";
  const next = question.next.map((step, at): NextStep => {
    const made = question.made[at] ?? null;
    return { at, step, made: made === null ? null : { number: made, url: item && GITHUB_REPO.test(item.repo) ? issueUrl(item.repo, made) : null } };
  });
  return {
    head: `${ASK_WORDS.report} · ${subject}flow ${flowName}`,
    title: item?.title ?? question.question,
    question: question.question,
    findings: question.findings,
    nothingFound: found ? null : NOTHING_FOUND,
    evidence: { label: found ? "Evidence" : "What it checked", lines: question.evidence },
    next,
    open: next.filter((each) => each.made === null).map((each) => each.at),
    share: item !== undefined && hasIssue(item) ? "comment" : "copy",
    posted: question.posted,
    text: question.text,
    preview: commentPreview(question.text),
  };
}

/**
 * The steps Make issues sends: the ones the user left ticked (`kept`, null while untouched: every open one), never a
 * step already made (the engine refuses it), in the report's order.
 */
export function tickedSteps(kept: readonly number[] | null, open: readonly number[]): number[] {
  return kept === null ? [...open] : open.filter((at) => kept.includes(at));
}

/** Make issues' button for `ticked` next steps: "Make 2 issues", "Make 1 issue"; "Make issues" with none ticked. */
export function makeIssuesWords(ticked: number): string {
  return ticked === 0 ? REPORT_ANSWERS.makeIssues : `Make ${ticked} ${ticked === 1 ? "issue" : "issues"}`;
}

/** What a closed REPORT card says of the user's answer `answer`; null with none. */
export function reportAnswered(answer: string | null | undefined): string | null {
  if (answer === null || answer === undefined) {
    return null;
  }
  if (answer === REPORT_ANSWERS.post) {
    return "You posted it as a comment";
  }
  if (answer === REPORT_ANSWERS.done) {
    return "You closed it";
  }
  if (answer === REPORT_ANSWERS.makeIssues) {
    return "You made issues of the ticked steps";
  }
  return `You answered: ${answer}`;
}
