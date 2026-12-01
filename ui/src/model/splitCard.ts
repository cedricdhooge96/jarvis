/*
 * The split card (issue #37): a `choice` the engine asks (`split-<item>-<k>`) when an Item another person's open issue
 * blocks holds a part for the user (an action list's line that names the user's login). Its draft is the sub-issue
 * its Yes makes: the title on the first line, then, after a blank line, the body it copies ("Part of #<n>", the
 * user's lines and where they came from). The answers stay the Question's options, "Yes, make the sub-issue" or "No,
 * wait for the blocker", or the user's own words: their first line the title, the other lines what it covers.
 */
import type { StoredQuestion } from "./types";

/** The id lead of a split card, `split-<item>-<k>`, as the engine names it. */
const SPLIT_LEAD = "split-";

export type SplitCard = {
  /** The sub-issue's title. */
  title: string;
  /** The text its body copies, as written. */
  body: string;
};

/** Null for any Question but a split card (a `choice` about an Item whose id is `split-<item>-<k>`, with its draft). */
export function splitCard(question: StoredQuestion): SplitCard | null {
  if (question.kind !== "choice" || question.item === null || !question.id.startsWith(SPLIT_LEAD) || !question.draft) {
    return null;
  }
  const at = question.draft.indexOf("\n\n");
  const title = (at === -1 ? question.draft : question.draft.slice(0, at)).trim();
  const body = at === -1 ? "" : question.draft.slice(at + 2).trim();
  return title === "" ? null : { title, body };
}
