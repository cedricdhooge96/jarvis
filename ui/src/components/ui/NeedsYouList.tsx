import type { ComponentProps, ReactNode } from "react";
import { ASK_WORDS, type AskKind } from "../../model/ask";
import { FOCUS_RING } from "./focusRing";
import { PRESSED } from "./pressed";
import { QUESTION_FRAME, QUESTION_GLOW, QUESTION_INK } from "./questionFrame";
import { recipe } from "./recipe";

/*
 * A phone's Needs you list (board 7.6): the gold "Needs you (n)" caption, then one compact row per open card, each its
 * ask's word in a chip of its kind that breathes (board 0.1: the colour says who acts, the motion how urgent), then the
 * card's title on one line. A row's press opens its card, which holds the whole title (so the cut title has its touch
 * path). A row is 44px high, the phone's smallest touch target (the board draws it lower).
 */

/** The caption: board 7.6's `.lbl` in the question's gold, the user's to act on. */
const caption = recipe({
  base: "font-mono text-xs tracking-widest text-state-question uppercase max-wide:text-sm/[inherit]",
  variants: {},
  defaults: {},
});

/** A row: the panel's edge round it, its chip and title on one line, the pressed tint under them. */
const row = recipe({
  base: `flex min-h-11 w-full items-center gap-2 border border-edge bg-transparent px-2 text-left text-sm/[normal] ${FOCUS_RING} ${PRESSED.tint}`,
  variants: {},
  defaults: {},
});

/**
 * The ask's chip (board 7.6's `.chip.k-*` with `.st-bbreathe`): its word in its kind's ink and frame, at least as wide
 * as the longest word so the titles line up; it glows in its kind's colour, a permission at the pulse's pace, and stands
 * still with reduced motion.
 */
const chip = recipe({
  base: "inline-flex min-w-18 flex-none justify-center border px-1.5 font-mono text-xs/[normal] tracking-widest whitespace-nowrap uppercase motion-reduce:animate-none",
  variants: {
    frame: QUESTION_FRAME,
    ink: QUESTION_INK,
    move: QUESTION_GLOW,
  },
  defaults: { frame: "question", ink: "question", move: "question" },
});

export type NeedsYouListProps = {
  /** How many cards wait: the caption's count. */
  count: number;
  /** The rows (`NeedsYouList.Row`). */
  children: ReactNode;
};

/** The list: its caption, then its rows. `data-part="needs-you"` names it for a spec. */
function NeedsYouListRoot({ count, children }: NeedsYouListProps) {
  return (
    <section className="flex flex-col gap-1.5" data-part="needs-you" aria-label="Needs you">
      <p className={caption()}>{`Needs you (${count})`}</p>
      <ul className="flex flex-col gap-1.5">{children}</ul>
    </section>
  );
}

export type NeedsYouRowProps = Omit<ComponentProps<"button">, "className" | "style" | "children" | "type"> & {
  /** The ask's kind: its chip's word, colour and motion. */
  kind: AskKind;
  /** The card's title, on one line. */
  title: string;
};

/** One card's row: a button that opens its card. `data-action="open-ask"`, `data-part` `ask-kind` and `ask-title` name its parts. */
function NeedsYouRow({ kind, title, ...button }: NeedsYouRowProps) {
  return (
    <li>
      <button type="button" data-action="open-ask" {...button} className={row()}>
        <span className={chip({ frame: kind, ink: kind, move: kind })} data-part="ask-kind">
          {ASK_WORDS[kind]}
        </span>
        <span className="min-w-0 flex-1 truncate" data-part="ask-title">
          {title}
        </span>
      </button>
    </li>
  );
}

/** Board 7.6's Needs you list: `NeedsYouList` with its `NeedsYouList.Row`s. */
export const NeedsYouList = Object.assign(NeedsYouListRoot, { Row: NeedsYouRow });
