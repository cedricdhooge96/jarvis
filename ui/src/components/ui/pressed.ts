/*
 * The library's pressed look: what a control shows while a finger or the mouse holds it down.
 * A phone shows no hover and no focus ring for a tap, so this is its one sign that a press landed;
 * a mouse press shows it over the hover look. Each look is a complete static string here, so
 * Tailwind's scanner finds every class whole, and a recipe composes it whole (Ruling F2, the
 * `focusRing.ts` precedent).
 *
 * `pressed:` is the `@custom-variant` in `index.css`: `:active` on a live control only, never on a
 * `disabled` or `aria-disabled="true"` one. It is a colour only, nothing moves, so reduced motion
 * needs no rule of its own. The colours are semantic tokens: the tone's own fill, `--color-pressed`
 * (the step past a fill) and `--color-pressed-tint` (under words that keep their colours).
 */
export const PRESSED = {
  /** An outlined or bare control in the accent: it fills with the accent, its words on the fill. */
  accent: "pressed:border-accent pressed:bg-accent pressed:text-fg-on-fill",
  /** An outlined or bare control in the danger tone: it fills red. */
  danger: "pressed:border-danger pressed:bg-danger pressed:text-fg-on-fill",
  /** An outlined control in the plan's violet (the Plan card's Change…): it fills violet. */
  plan: "pressed:border-state-plan pressed:bg-state-plan pressed:text-fg-on-fill",
  /** An outlined control in the QA orange (board R.6's Run QA): it fills orange. */
  qa: "pressed:border-state-qa pressed:bg-state-qa pressed:text-fg-on-fill",
  /** Pass, unmarked: it fills green. */
  success: "pressed:border-success pressed:bg-success pressed:text-fg-on-fill",
  /** Not testable, unmarked (issue #82): it fills with the muted tone. */
  muted: "pressed:border-fg-muted pressed:bg-fg-muted pressed:text-fg-on-fill",
  /** A control filled at rest (the primary button, a marked verdict): one step past its hover, to the pressed highlight. */
  filled: "pressed:border-pressed pressed:bg-pressed pressed:text-fg-on-fill",
  /** The attention button, tinted at rest and filled on hover: filled, edged in the pressed highlight. */
  attention: "pressed:border-pressed pressed:bg-attention pressed:text-fg-on-fill",
  /** A row whose words keep their own colours (an option, a test, a badge, a switch): the pressed tint under them. */
  tint: "pressed:border-accent-hover pressed:bg-pressed-tint",
} as const;

/**
 * `PRESSED.accent` worn by a part inside the pressed control: the +/− box of a `FoldToggle`
 * (`group/fold`) and the worded box of a `HeadToggle` (`group/head`), whose hit area is larger than
 * what shows. Tailwind needs each group's name written whole, so each is its own string.
 */
export const PRESSED_IN_GROUP = {
  fold: "group-pressed/fold:border-accent group-pressed/fold:bg-accent group-pressed/fold:text-fg-on-fill",
  head: "group-pressed/head:border-accent group-pressed/head:bg-accent group-pressed/head:text-fg-on-fill",
} as const;
