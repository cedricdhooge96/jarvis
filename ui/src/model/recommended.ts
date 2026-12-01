/* The option a Question recommends: one rule for every card (issue #25). */

/** A letter or a digit: an option the recommendation starts with must end where a word of it ends. */
const WORD_GOES_ON = /^[\p{L}\p{N}]/u;

/**
 * The index of the option `recommended` names, -1 for none. The engine names an option word for word (a rating
 * Question by its index since issue #25, a yes/no confirm, MERGE?, clean up, setup); a rating Question asked before
 * that holds the rater's sentence, which names the longest option it starts with, in any case, where a word of the
 * sentence ends ("List A only, joining each row…" names "List A only"; "Also…" names no "A"). The plain cards
 * (`questionCard`) and the clean-up card read it.
 */
export function recommendedIndex(options: readonly string[], recommended: string | null | undefined): number {
  if (typeof recommended !== "string" || recommended === "") {
    return -1;
  }
  const exact = options.indexOf(recommended);
  if (exact >= 0) {
    return exact;
  }
  let found = -1;
  options.forEach((option, index) => {
    const head = recommended.slice(0, option.length);
    const starts = option !== "" && head.toLowerCase() === option.toLowerCase() && !WORD_GOES_ON.test(recommended.slice(option.length));
    if (starts && (found < 0 || option.length > (options[found]?.length ?? 0))) {
      found = index;
    }
  });
  return found;
}
