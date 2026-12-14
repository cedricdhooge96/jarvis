/*
 * The Review card (the Review desk, board R.5): one PR the user reviews, from the engine's `review` Question. Its head
 * counts the desk's focus queue, its facts are the PR's author, size and checks, then the quick read's summary, risk and
 * proposal; its answers are the engine's, the proposed one primary. A failed read proposes nothing, so no answer is
 * primary. A deep review of the card's head (board R.6, `deepCard`) brings its draft: the summary and threads the user
 * edits, its own proposal, Run QA where the head may run code, and, once a push made the draft stale, Deep review again.
 * Pure: no React, no transport.
 */
import type { DeepQa } from "../protocol/generated/DeepQa";
import type { DraftThread } from "../protocol/generated/DraftThread";
import type { Item } from "../protocol/generated/Item";
import type { Question } from "../protocol/generated/Question";
import type { QuestionId } from "../protocol/generated/QuestionId";
import type { ReviewAnswer } from "../protocol/generated/ReviewAnswer";
import type { ReviewItemView } from "../protocol/generated/ReviewItemView";
import type { ReviewThread } from "../protocol/generated/ReviewThread";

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

/** "no findings", "1 finding", "3 findings": the engine's words for a deep review's count. */
export function findingsWords(count: number): string {
  return count === 0 ? "no findings" : count === 1 ? "1 finding" : `${count} findings`;
}

/** Why a head runs none of the PR's code: it is in a fork, or its fork state was not read. */
export type ForkState = "fork" | "unread";

/** Board R.6's fork line, by why the head runs no code. */
export const FORK_LINES: Record<ForkState, string> = {
  fork: "Head in a fork: only the reviewers read the code. No install, no checks, no QA.",
  unread: "Head's fork state not read: only the reviewers read the code. No install, no checks, no QA.",
};

/** The same in the facts line (board R.6: "outside-dev · head in a fork · +6 −2 · 1 file"). */
const FORK_FACTS: Record<ForkState, string> = { fork: "head in a fork", unread: "fork state not read" };

/**
 * Whether the item's head runs no code, and why: the engine's view says it runs none (`headInFork`, also for a fork state
 * not read), and the stored fork state says which. Null: it may run code.
 */
export function forkOf(item: { requestedReview?: Pick<NonNullable<Item["requestedReview"]>, "headInFork">; review?: Pick<ReviewItemView, "headInFork"> } | undefined): ForkState | null {
  if (item?.review?.headInFork !== true) {
    return null;
  }
  return item.requestedReview?.headInFork === true ? "fork" : "unread";
}

/**
 * The card's facts line before its checks: "teammate-a · +64 −8 · 4 files · " (a phone leaves the files out, board
 * R.5), and on a head that runs no code, R.6's "outside-dev · head in a fork · +6 −2 · 1 file" on a phone too, with no
 * checks part: no check ran on it. `checks` is null then.
 */
export function factsWords(card: Pick<ReviewCardView, "facts">, fork: ForkState | null, wide: boolean): { lead: string; checks: string | null } {
  const [author, ...size] = card.facts.line.split(" · ");
  // R.6's phone fork card keeps the files count that R.5's phone leaves out.
  const parts = [author, ...(fork === null ? [] : [FORK_FACTS[fork]]), ...size, ...(wide || fork !== null ? [card.facts.files] : [])];
  return fork === null ? { lead: `${parts.join(" · ")} · `, checks: card.facts.checks } : { lead: parts.join(" · "), checks: null };
}

/** A commit as the card names it: its first seven characters, as GitHub shows a commit. */
const short = (oid: string) => oid.slice(0, 7);

/** One thread of a draft as the card draws it: its place, its words, and whether its finding blocks. */
export type DraftThreadView = { index: number; place: string; body: string; blocks: boolean };

/** What the card shows of the item's deep review (board R.6). */
export type DeepCardView =
  /** None yet, or one of another head: Deep review starts one (`deepReview`). */
  | { kind: "none" }
  /** "Deep review runs.": no second one. */
  | { kind: "running" }
  /** It failed: Deep review runs it again. */
  | { kind: "failed" }
  /** Its draft of the card's head waits for the user's press. */
  | {
      kind: "draft";
      /** "Deep review of a1b2c3d: 2 reviewers and the checks ran. 3 findings. The draft waits here." */
      line: string;
      proposed: ReviewAnswer;
      /** "Proposed: request changes (a finding blocks)". */
      proposal: string;
      /** Run QA is offered: the head may run code. */
      runQa: boolean;
      /** Where its QA stands, in a line; null before any. */
      qa: { line: string; busy: boolean; url: string | null } | null;
    }
  /** Its draft is of the card's head, and a push moved the PR past it (`draftStale`): Deep review again is proposed. */
  | {
      kind: "stale";
      /** "Stale: this draft is for a1b2c3d, an older commit. The head is now e4f5a6b." */
      banner: string;
      proposal: string;
      /** Why Approve is off and where the others go. */
      note: string;
    };

/** "2 reviewers and the checks ran", "1 reviewer ran"; null for a draft of before Task 19b, which says neither. */
function ranWords({ reviewers, checks }: { reviewers?: number; checks?: string }): string | null {
  if (reviewers === undefined || checks === undefined) {
    return null;
  }
  const who = reviewers === 1 ? "1 reviewer" : `${reviewers} reviewers`;
  return checks === "notRun" ? `${who} ran` : `${who} and the checks ran`;
}

/** Where a deep review's QA stands, in the card's words; `busy` while it holds its port or runs. */
function qaWords(qa: DeepQa): { line: string; busy: boolean; url: string | null } {
  const url = qa.url ?? null;
  switch (qa.state) {
    case "waiting":
      return { line: "QA waits for its port.", busy: true, url: null };
    case "serving":
      return { line: "QA: the server starts.", busy: true, url };
    case "authoring":
      return { line: "QA: the QA author writes the tests.", busy: true, url };
    case "running":
      return { line: "QA runs the tests.", busy: true, url };
    case "failed":
      return { line: `QA failed: ${(qa.error ?? "no reason given").replace(/\.$/, "")}.`, busy: false, url: null };
    case "done": {
      const passed = qa.verdicts.filter(([, verdict]) => verdict === "pass").length;
      const failed = qa.verdicts.filter(([, verdict]) => verdict === "fail").length;
      return { line: `QA done: ${passed} passed, ${failed} failed.`, busy: false, url: null };
    }
  }
}

/** The capitalised first word: "3 findings." stays, "no findings" reads "No findings". */
const capital = (words: string) => `${words.charAt(0).toUpperCase()}${words.slice(1)}`;

/**
 * The deep review of the card's item as the card shows it. Its draft counts only while it is of the card's head (the
 * engine sends a draft's answer at that commit, `review_card::take`): a draft of another head shows as none.
 */
export function deepCard(question: Pick<ReviewQuestion, "head">, item: { requestedReview?: Item["requestedReview"]; review?: Pick<ReviewItemView, "draftStale" | "headInFork"> } | undefined): DeepCardView {
  const requested = item?.requestedReview;
  const deep = requested?.deep;
  if (deep === undefined) {
    return { kind: "none" };
  }
  if (deep.state === "running") {
    return { kind: "running" };
  }
  if (deep.state === "failed" && deep.head === question.head) {
    return { kind: "failed" };
  }
  const draft = deep.draft;
  if (deep.state !== "ready" || draft === undefined || deep.head !== question.head) {
    return { kind: "none" };
  }
  if (item?.review?.draftStale === true) {
    return {
      kind: "stale",
      banner: `Stale: this draft is for ${short(deep.head)}, an older commit. The head is now ${short(requested!.head)}.`,
      proposal: "Proposed: deep review again",
      note: `Approve is refused on a stale draft. Request changes and Comment go to ${short(deep.head)}, the commit that was reviewed.`,
    };
  }
  const ran = ranWords(draft);
  const found = draft.findings === undefined ? null : `${capital(findingsWords(draft.findings))}.`;
  const line = [`Deep review of ${short(deep.head)}${ran === null ? "." : `: ${ran}.`}`, found, "The draft waits here."].filter((part) => part !== null).join(" ");
  // The engine proposes a change request only when a finding blocks, which may be one with no line and so no thread.
  const blocks = draft.proposed === "requestChanges";
  return {
    kind: "draft",
    line,
    proposed: draft.proposed,
    proposal: `Proposed: ${proposalWords(draft.proposed)}${blocks ? " (a finding blocks)" : ""}`,
    runQa: item?.review?.headInFork !== true,
    qa: deep.qa === undefined ? null : qaWords(deep.qa),
  };
}

/** A draft's answers (board R.6): the proposed one first, then Request changes, Comment, Approve; a draft is findings first. */
const DRAFT_ORDER: readonly ReviewAnswer[] = ["requestChanges", "comment", "approve", "takeOver"];

/** The card's answers in a draft's order, the draft's proposal primary. */
export function draftAnswers(answers: readonly ReviewAnswer[], proposed: ReviewAnswer | null): ReviewAnswerView[] {
  return answers
    .toSorted((left, right) => DRAFT_ORDER.indexOf(left) - DRAFT_ORDER.indexOf(right))
    .toSorted((left, right) => Number(right === proposed) - Number(left === proposed))
    .map((answer) => ({ answer, label: REVIEW_ANSWER_WORDS[answer], primary: answer === proposed, opensText: false }));
}

/** The draft's threads the user kept (`dropped` names the others), each with the user's words (`edited`) or the draft's. */
export function keptThreads(threads: readonly DraftThread[], dropped: ReadonlySet<number>, edited: (index: number) => string | undefined): DraftThreadView[] {
  return threads.flatMap((thread, index) => (dropped.has(index) ? [] : [{ index, place: `${thread.path}:${thread.line}`, body: edited(index) ?? thread.body, blocks: thread.blocks === true }]));
}

/** The threads a draft's answer sends: each kept one as GitHub takes it, the engine's judgment left on the draft. */
export function sentThreads(threads: readonly DraftThread[], kept: readonly DraftThreadView[]): ReviewThread[] {
  return kept.map(({ index, body }) => {
    const { path, line, side } = threads[index]!;
    return { path, line, side, body };
  });
}
