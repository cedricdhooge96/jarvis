/*
 * The library's keyboard focus ring (a 2px cyan-hover outline),
 * written once and composed whole into each primitive's recipe (Ruling F2, the `chipBox.ts`
 * precedent). Each constant is a complete static string in this file, so Tailwind's scanner finds
 * every class; a primitive adds it as a whole, never a fragment of it.
 */

/** The ring 2px outside the control's border. */
export const FOCUS_RING = "focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-focus";

/** The ring 2px inside the border, for a control that fills its box (a row, a stepper's button, a boxed field). */
export const FOCUS_RING_INSET = "focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-focus";
