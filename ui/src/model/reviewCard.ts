/*
 * The Review card (the Review desk, board R.5): one PR the user reviews, from the engine's `review` Question. Its head
 * counts the desk's focus queue, its facts are the PR's author, size and checks, then the quick read's summary, risk and
 * proposal; its answers are the engine's, the proposed one primary. A failed read proposes nothing, so no answer is
 * primary. Pure: no React, no transport.
 */
import type { Item } from "../protocol/generated/Item";
import type { Question } from "../protocol/generated/Question";
import type { QuestionId } from "../protocol/generated/QuestionId";
import type { ReviewAnswer } from "../protocol/generated/ReviewAnswer";

/** A `review` Question with its id, as the card reads it. */
export type ReviewQuestion = Extract<Question, { kind: "review" }> & { id: QuestionId };

/** Each answer's words on its button, and in a closed card's "You answered". */
export const REVIEW_ANSWER_WORDS: Record<ReviewAnswer, string> = {
  approve: "Approve",
  requestChanges: "Request changes",
  comment: "Comment",
  takeOver: "Take over",
};

/** One answer of the card: its wire word, its words, whether the read proposes it, and whether it opens the text field. */
export type ReviewAnswerView = { answer: ReviewAnswer; label: string; primary: boolean; opensText: boolean };

export type ReviewCardView = {
  /** "REVIEW? 2 of 20 · PR #482": the focus queue's place, then the PR. */
  head: string;
  /** The repository's short name, at the head's end ("api"). */
  repo: string;
  title: string;
  /** "dependabot · +41 −12", the files apart ("6 files": board R.5's phone leaves them out), and the checks: a failing check is red. */
  facts: { line: string; files: string; checks: string; checksFail: boolean };
  /** The read's summary; null when the read failed or none came. */
  summary: string | null;
  /** "The read failed: <why>."; null when it did not fail. */
  failure: string | null;
  /** "Risk medium", or "Risk unknown" with no read to say. */
  risk: string;
  /** "Proposed: take over", or "No proposal". */
  proposal: string;
  /** The answers in the engine's order. */
  answers: ReviewAnswerView[];
  /** The same answers, the proposed one first: the phone's order under More answers. */
  byProposal: ReviewAnswerView[];
  /** GitHub's pages of the PR; null while its Item has not come, so no link names a PR the card cannot number. */
  diffUrl: string | null;
  prUrl: string | null;
};

/** A change request and a comment need the review's text; an approval and a take over go with none. */
const OPENS_TEXT: ReadonlySet<ReviewAnswer> = new Set(["requestChanges", "comment"]);

/** A bot's login as GitHub shows it on the PR: without the `[bot]` the engine adds. */
function authorWords(author: string): string {
  return author.replace(/\[bot\]$/, "");
}

/** The checks in a few words; a failed or cancelled one is a fail, which the card shows red. */
function checksWords({ pass, fail, pending, cancel }: ReviewQuestion["checks"]): { checks: string; checksFail: boolean } {
  const failed = fail + cancel;
  if (failed > 0) {
    return { checks: failed === 1 ? "1 check fails" : `${failed} checks fail`, checksFail: true };
  }
  if (pending > 0) {
    return { checks: "checks running", checksFail: false };
  }
  return { checks: pass > 0 ? "checks green" : "no checks", checksFail: false };
}

/** The proposal in running words: "take over", "request changes". */
function proposalWords(answer: ReviewAnswer): string {
  return REVIEW_ANSWER_WORDS[answer].toLowerCase();
}

/**
 * The card of a `review` Question about `item`, the `position`-th of the focus queue's `total` cards. A lone card names
 * no count. The proposed answer is primary only when the read did not fail and the card offers it. An Item that has not
 * reached the page yet gives no PR number and no links, and the repository stands for the title.
 */
export function reviewCard(
  question: ReviewQuestion,
  item: Pick<Item, "n" | "title"> | undefined,
  { position, total }: { position: number; total: number },
): ReviewCardView {
  const { read } = question;
  const failed = read !== null && read.error !== undefined;
  const proposed = !failed && question.proposed !== null && question.answers.includes(question.proposed) ? question.proposed : null;
  const answers = question.answers.map((answer) => ({ answer, label: REVIEW_ANSWER_WORDS[answer], primary: answer === proposed, opensText: OPENS_TEXT.has(answer) }));
  const { additions, deletions, files } = question.size;
  const prUrl = item === undefined ? null : `https://github.com/${question.repo}/pull/${item.n}`;
  return {
    head: `REVIEW?${total > 1 ? ` ${position} of ${total}` : ""}${item === undefined ? "" : ` · PR #${item.n}`}`,
    repo: question.repo.split("/").at(-1) ?? question.repo,
    title: item?.title ?? question.repo,
    facts: { line: `${authorWords(question.author)} · +${additions} −${deletions}`, files: `${files} ${files === 1 ? "file" : "files"}`, ...checksWords(question.checks) },
    summary: read === null || failed || read.summary === "" ? null : read.summary,
    failure: failed ? `The read failed: ${read.error!.replace(/\.$/, "")}.` : null,
    risk: read === null || failed ? "Risk unknown" : `Risk ${read.risk}`,
    proposal: proposed === null ? "No proposal" : `Proposed: ${proposalWords(proposed)}`,
    answers,
    byProposal: answers.toSorted((left, right) => Number(right.primary) - Number(left.primary)),
    diffUrl: prUrl === null ? null : `${prUrl}/files`,
    prUrl,
  };
}

/** What the text field of `answer` starts from: the user's own words of a send that was not sent, else the read's draft. */
export function reviewText(question: ReviewQuestion, answer: ReviewAnswer): string {
  if (question.unsent !== undefined && question.unsent.event === answer) {
    return question.unsent.body;
  }
  return question.read?.draft ?? "";
}
