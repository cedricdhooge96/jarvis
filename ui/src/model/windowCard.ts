/*
 * The plain-word cards (board 5.13, spec §5.5): the ceiling card ("Stronger model?") and the window card ("Usage"). Both
 * are gold questions: their kind is a question's, and what sets them apart is the word of their head and, on the
 * window card, the bar of the window it asks about (the Question's typed `window`, `WindowFacts`). The engine names
 * them by their ids (`ceiling-<item>-<k>`, `usage-<item>-<k>`), which is how the HUD tells them apart.
 */

/** The head word of a ceiling card (board 5.13: "Stronger model?"). */
export const CEILING_HEAD = "STRONGER MODEL?";

/** The head word of a window card (board 5.13: "Usage"). */
export const USAGE_HEAD = "USAGE";

/** Whether `id` is `<prefix>-<item>-<k>`: the engine's id of a card about `item`, its counter a number. */
function isCardOf(id: string, prefix: string, item: string): boolean {
  const head = `${prefix}-${item}-`;
  return id.startsWith(head) && /^\d+$/.test(id.slice(head.length));
}

/**
 * The head word of a plain-word card (`ceiling-<item>-<k>`, `usage-<item>-<k>`); null for any other Question. The Item
 * is part of the match, so a repository named `usage` does not make its Items' ordinary questions window cards.
 */
export function plainHead(question: { id: string; item: string | null }): typeof CEILING_HEAD | typeof USAGE_HEAD | null {
  const { id, item } = question;
  if (item === null) {
    return null;
  }
  if (isCardOf(id, "ceiling", item)) {
    return CEILING_HEAD;
  }
  return isCardOf(id, "usage", item) ? USAGE_HEAD : null;
}
