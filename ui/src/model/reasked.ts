/* A Question the engine asked again because it did not take the answer before it. */
import type { QuestionId } from "../protocol/generated/QuestionId";
import type { Timestamp } from "../protocol/generated/Timestamp";
import type { ReplyIndex } from "./question";
import type { QuestionDoc } from "./types";

/** The answer the engine did not take before a Question was asked again: its Question, its text, the engine's note and when. */
export type RefusedAnswer = { question: QuestionId; answer: string; note: string; at: Timestamp };

/** What a refused Question says of its asking again: the Question it was asked again as, the note and when. */
export type AskedAgain = { question: QuestionId; note: string; at: Timestamp };

/** A permission prompt has no `question`: its words are its call. */
type Asked = Pick<QuestionDoc, "id" | "kind" | "item" | "askedAt"> & { question?: string; repo?: string };

/** The longest stretch of a refused answer a card quotes. */
const QUOTED_CHARACTERS = 120;

/**
 * The answer refused before each Question asked again, by the id of the Question asked again. The engine's
 * `asked_again` (answers.rs, every "asked again" note: "answer Yes or No", "not a GitHub login", "answer one of the
 * options", the design's URL or pick) takes the answer with its note at `now` and asks the same Question (same kind,
 * words, Item and repository) again at that `now` under a new id, keeping the first: so the link is an answer to a
 * Question as asked (`replies`, every reply, not only the newest: a second device's answer after it is taken
 * `superseded`) taken with a note at the instant the same Question was asked again. The ids are not read: a merge
 * ask's first id has no `-<k>`. An approval is no answer, and a permission prompt is never asked again so.
 *
 * The flow file card is asked again under its own id with a new `askedAt` (Ruling R37: a Yes to an offer the flows
 * changed under is taken `superseded`): it links to itself, so its card says why the Yes was not taken.
 *
 * The limit: a gate the engine replaces with a new plan (`gate::gate`, `later_gate`) under a new `askedAt` and new
 * words, after it was asked again, is no longer that Question, so its refusal is not shown on it.
 */
export function refusedAnswers(questions: readonly Asked[], replies: ReplyIndex): Map<QuestionId, RefusedAnswer> {
  const links = new Map<QuestionId, RefusedAnswer>();
  for (const before of questions) {
    if (before.kind === "permission") {
      continue;
    }
    for (const reply of replies.get(before.id) ?? []) {
      if (reply.kind !== "answer" || reply.questionAskedAt !== before.askedAt || reply.clarify === true || !reply.note || !reply.doneAt) {
        continue;
      }
      const takenAt = Date.parse(reply.doneAt);
      const again = questions.find(
        (question) =>
          question.id !== before.id &&
          question.kind === before.kind &&
          question.question === before.question &&
          question.item === before.item &&
          question.repo === before.repo &&
          Date.parse(question.askedAt) === takenAt,
      );
      if (again) {
        links.set(again.id, { question: before.id, answer: reply.answer, note: reply.note, at: reply.doneAt });
      }
    }
    // The flow file card is asked again under its own id (Ruling R37): its Yes to the card as asked before, taken with
    // a note at the instant the card was asked again.
    if (before.kind === "flowFile") {
      const refused = (replies.get(before.id) ?? []).findLast(
        (reply) => reply.kind === "answer" && reply.questionAskedAt !== before.askedAt && !!reply.note && !!reply.doneAt && Date.parse(reply.doneAt) === Date.parse(before.askedAt),
      );
      if (refused?.kind === "answer" && refused.note && refused.doneAt) {
        links.set(before.id, { question: before.id, answer: refused.answer, note: refused.note, at: refused.doneAt });
      }
    }
  }
  return links;
}

/**
 * What a Question asked again says of the answer before it: `Your answer "<text>" was not taken: <note>`, the answer's
 * first line only and at most 120 characters of it, cut with "…".
 */
export function refusalText({ answer, note }: Pick<RefusedAnswer, "answer" | "note">): string {
  const [first = ""] = answer.trim().split("\n");
  // By code points, so an emoji is never cut into half a surrogate pair.
  const line = [...first.trim()];
  const isCut = line.length > QUOTED_CHARACTERS || line.join("") !== answer.trim();
  return `Your answer "${line.slice(0, QUOTED_CHARACTERS).join("")}${isCut ? "…" : ""}" was not taken: ${note}`;
}
