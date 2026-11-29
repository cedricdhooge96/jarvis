import { recipe } from "./recipe";

/**
 * The one drawn check box of the HUD (`TickList`'s rows, `TickCard`'s head): the native box covers its whole row and
 * the row's top rule, unseen, so the row is its touch target (44px on a phone) and every press lands on it. What
 * shows is the drawn box beside it.
 */
export const tickInput = recipe({
  base: "peer absolute inset-x-0 -top-px bottom-0 m-0 cursor-pointer opacity-0",
  variants: {},
  defaults: {},
});

/** The drawn box: the edge colour, filled in the accent with its tick (drawn, so it is no word of the row) once ticked; the focus ring is the box's. */
export const tickBox = recipe({
  base: "flex size-4 shrink-0 items-center justify-center border border-edge bg-surface-field text-xs/none text-fg-on-fill peer-checked:border-accent peer-checked:bg-accent peer-checked:after:content-['✓'] peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2 peer-focus-visible:outline-focus",
  variants: {},
  defaults: {},
});
