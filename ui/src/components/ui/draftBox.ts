import { recipe } from "./recipe";

/**
 * The boards' `.draft` box, one recipe for its two primitives: a card's draft (`Card.Draft`) and a labelled list of
 * lines (`LineList`). A 1px edge over the field's ground, 12px in; `mono` is `.draft.mono` (board 6.2's file box,
 * board 6.4's fix rounds): the mono face at 12px, a long word breaking anywhere.
 */
export const draftBox = recipe({
  base: "border border-edge bg-surface-field p-3 whitespace-pre-wrap",
  variants: { face: { body: "", mono: "font-mono text-xs [overflow-wrap:anywhere]" } },
  defaults: { face: "body" },
});
