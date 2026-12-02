/*
 * A Worker's choice (issue #62): a `choice` the Item's Worker asked with its `QUESTION:` line, of Yes and No or of its
 * own options (`engine/src/domain/worker_question.rs`). Its evidence is the engine's "asked by worker <name>"; a
 * Brainstorm session's card (`brainstorm`'s `isSessionChoice`) is no such choice. Its card offers the user's own answer
 * as one more option, Other, which opens the free answer; it has no "I need to clarify". Its answer, the option or the
 * user's text, goes to the Worker as a text answer does.
 */
import { isSessionChoice } from "./brainstorm";

/**
 * The engine's evidence of a Question a Worker asked: `asked by worker <name>`, then, when the Worker said what it read
 * before it asked (issue #79), `. Checked: <what it read>`.
 */
const ASKED_BY_WORKER = /^asked by worker \S+?(\. Checked: [\s\S]+)?$/;

/** Whether `question` is a Worker's choice (not a Brainstorm session's). */
export function isWorkersChoice(question: { kind: string; evidence?: unknown }): boolean {
  return (
    question.kind === "choice" && typeof question.evidence === "string" && ASKED_BY_WORKER.test(question.evidence) && !isSessionChoice(question)
  );
}
