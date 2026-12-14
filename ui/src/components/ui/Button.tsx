import type { ComponentProps } from "react";
import { recipe } from "./recipe";
import { FOCUS_RING, FOCUS_RING_INSET } from "./focusRing";
import { PRESSED } from "./pressed";

/*
 * Hover and the pressed look (`pressed.ts`) act only on a live button: neither `disabled` nor
 * `aria-disabled="true"`. Both look disabled; only `disabled` leaves the tab order.
 */
const button = recipe({
  base: "cursor-pointer disabled:cursor-not-allowed aria-disabled:cursor-not-allowed",
  variants: {
    variant: {
      primary:
        `border border-accent bg-accent font-mono text-fg-on-fill uppercase hover:not-disabled:not-aria-disabled:bg-accent-hover ${PRESSED.filled} aria-pressed:not-disabled:not-aria-disabled:border-pressed aria-pressed:not-disabled:not-aria-disabled:bg-pressed ${FOCUS_RING} disabled:border-edge disabled:bg-transparent disabled:text-fg-muted aria-disabled:border-edge aria-disabled:bg-transparent aria-disabled:text-fg-muted`,
      secondary:
        `border border-accent bg-transparent font-mono text-accent uppercase hover:not-disabled:not-aria-disabled:border-accent-hover hover:not-disabled:not-aria-disabled:text-accent-hover ${PRESSED.accent} ${FOCUS_RING} disabled:border-edge disabled:text-fg-muted aria-disabled:border-edge aria-disabled:text-fg-muted`,
      ghost:
        `min-h-11 w-full border-0 bg-transparent px-3 py-2 text-left font-body text-sm/[normal] text-fg hover:not-disabled:not-aria-disabled:text-accent-hover ${PRESSED.accent} ${FOCUS_RING_INSET} disabled:text-fg-muted aria-disabled:text-fg-muted`,
      // `.brief-toggle.m`: the brief's More and Less, borderless cyan capitals; a 44px hit area on the phone.
      link: `min-h-7 max-wide:min-h-11 max-wide:min-w-11 border-0 bg-transparent p-0 font-mono text-xs/[normal] tracking-widest text-accent uppercase hover:not-disabled:not-aria-disabled:text-accent-hover ${PRESSED.accent} ${FOCUS_RING} disabled:text-fg-muted aria-disabled:text-fg-muted`,
      // `.elsewhere-item.m`: an Item name on the elsewhere line. It sets `font: inherit`,
      // so it takes the text's 14px and 1.5 leading, not the base button's `normal` (Ruling 5d).
      attention: `min-h-9 border border-attention bg-attention-tint px-3 font-mono text-sm leading-normal text-attention max-wide:min-h-11 hover:not-disabled:not-aria-disabled:bg-attention hover:not-disabled:not-aria-disabled:text-fg-on-fill ${PRESSED.attention} ${FOCUS_RING} disabled:border-edge disabled:text-fg-muted aria-disabled:border-edge aria-disabled:text-fg-muted`,
      // `.btn.dim` (board 6.1's Wait): outlined in the edge colour, its words muted; hover lights them, a lock fades them.
      dim: `max-wide:min-w-11 border border-edge bg-transparent font-mono text-fg-muted uppercase hover:not-disabled:not-aria-disabled:border-fg-muted hover:not-disabled:not-aria-disabled:text-fg ${PRESSED.accent} ${FOCUS_RING} disabled:text-fg-muted/60 aria-disabled:text-fg-muted/60`,
      // `.btn.gold.pri` (board P1-A's Looks right): the gold card's recommended answer, filled gold; hover edges it in the text colour.
      "attention-primary": `border border-attention bg-attention font-mono text-fg-on-fill uppercase hover:not-disabled:not-aria-disabled:border-fg ${PRESSED.filled} ${FOCUS_RING} disabled:border-edge disabled:bg-transparent disabled:text-fg-muted aria-disabled:border-edge aria-disabled:bg-transparent aria-disabled:text-fg-muted`,
      // `.btn.gold` (board 3.5's Add a test setup as an Item): outlined gold capitals that fill gold when pressed.
      "attention-secondary": `border border-attention bg-transparent font-mono text-attention uppercase hover:not-disabled:not-aria-disabled:bg-attention-tint ${PRESSED.attention} ${FOCUS_RING} disabled:border-edge disabled:text-fg-muted aria-disabled:border-edge aria-disabled:text-fg-muted`,
      // `.btn.vio` (board 5.2's Change…): outlined in the plan's violet; it fills violet when pressed.
      plan: `border border-state-plan bg-transparent font-mono text-state-plan uppercase hover:not-disabled:not-aria-disabled:bg-state-plan-tint ${PRESSED.plan} ${FOCUS_RING} disabled:border-edge disabled:text-fg-muted aria-disabled:border-edge aria-disabled:text-fg-muted`,
      // `.mu` link (board 4.2's "Continue without an issue"): the body's words in the muted colour, underlined, at the
      // row's start; no box. A 44px hit area on the phone.
      // `.btn.ora` (board R.6's Run QA): outlined in the QA orange, the QA card's colour; it fills orange when pressed.
      qa: `border border-state-qa bg-transparent font-mono text-state-qa uppercase hover:not-disabled:not-aria-disabled:bg-state-qa-tint ${PRESSED.qa} ${FOCUS_RING} disabled:border-edge disabled:text-fg-muted aria-disabled:border-edge aria-disabled:text-fg-muted`,
      quiet: `min-h-7 max-wide:min-h-11 self-start border-0 bg-transparent p-0 text-left font-body text-sm/[normal] text-fg-muted underline underline-offset-2 hover:not-disabled:not-aria-disabled:text-fg ${PRESSED.accent} ${FOCUS_RING} disabled:cursor-not-allowed disabled:text-fg-muted/60 aria-disabled:text-fg-muted/60`,
      danger:
        `border border-danger bg-transparent font-mono text-danger uppercase hover:not-disabled:not-aria-disabled:bg-danger-tint ${PRESSED.danger} ${FOCUS_RING} disabled:border-edge disabled:text-fg-muted aria-disabled:border-edge aria-disabled:text-fg-muted`,
    },
  },
  defaults: { variant: "secondary" },
});

/**
 * A boxed button's size (the seven outlined or filled looks): its height, side padding, words' size and their spacing.
 * `regular`: 44px tall, 14px words, 14px in (12px on a phone). `compact`: 36px tall, 12px words, 8px in, on a desktop
 * (board 5.14's row of four commands, one line in the Item panel at 1280 wide); on a phone, where a row wraps
 * and every control a 44px touch target, it is regular.
 * The borderless looks (`ghost`, `link`, `quiet`) and `attention` keep their own.
 */
const padding = recipe({
  base: "",
  variants: {
    size: {
      regular: "min-h-11 px-3.5 text-sm/[normal] tracking-wider max-wide:px-3",
      compact: "min-h-9 px-2 text-xs/[normal] tracking-wide max-wide:min-h-11 max-wide:px-3 max-wide:text-sm/[normal] max-wide:tracking-wider",
    },
  },
  defaults: { size: "regular" },
});

/** The looks with a box whose side padding is `padding`'s. */
const BOXED: ReadonlySet<ButtonProps["variant"]> = new Set(["primary", "secondary", "dim", "attention-primary", "attention-secondary", "plan", "qa", "danger"]);

export type ButtonProps = Omit<ComponentProps<"button">, "className" | "style"> & {
  variant?: "primary" | "secondary" | "ghost" | "link" | "attention" | "attention-primary" | "attention-secondary" | "dim" | "danger" | "plan" | "qa" | "quiet";
  /** A boxed look's side padding: `regular` (default) or `compact` (a row of four in a narrow panel, board 5.14). */
  size?: "regular" | "compact";
};

/**
 * The outlined button's look for a link that acts as a button beside them (`TextLink.Download`'s
 * `button` look): one recipe, so the two never drift apart. Centred, as a link is no button box.
 */
export function outlinedLook(): string {
  return `${button({ variant: "secondary" })} ${padding()} inline-flex items-center justify-center no-underline`;
}

/**
 * A text button: `primary` (filled), `secondary` (outlined), `ghost` (a row toggle), `link` (the
 * brief's More), `attention` (an Item name on the elsewhere line), `attention-primary` and `attention-secondary` (the
 * setup card's Looks right and its test setup, gold filled and outlined), `dim` (the MERGE? card's Wait), `plan` (the
 * Plan card's Change…, outlined violet), `quiet` (board 4.2's muted "Continue without an issue") or `danger` (Stop).
 */
export function Button({ variant = "secondary", size = "regular", type = "button", ...rest }: ButtonProps) {
  const look = BOXED.has(variant) ? `${button({ variant })} ${padding({ size })}` : button({ variant });
  return <button type={type} {...rest} className={look} />;
}
