/**
 * How Settings' Search reads a query against a text (spec §6): by word starts, case-insensitive, so
 * a word half typed finds ("merg") and a word inside another does not ("port" is no Import). A
 * word is a run of letters and digits: "acme/demo" is the words "acme" and "demo".
 * Pure: no React, no transport.
 */

/** The words of `text`, lower case. */
function wordsIn(text: string): string[] {
  return text
    .toLowerCase()
    .split(/[^\p{L}\p{N}]+/u)
    .filter((word) => word !== "");
}

/** A query's words, lower case; none for an empty or blank query. */
export function queryWords(query: string): string[] {
  return wordsIn(query);
}

/** Whether every one of `words` starts a word of `texts`. */
export function holdsEvery(texts: readonly string[], words: readonly string[]): boolean {
  const held = texts.flatMap(wordsIn);
  return words.every((word) => held.some((each) => each.startsWith(word)));
}
