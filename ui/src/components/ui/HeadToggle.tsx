import type { ComponentProps, ReactNode } from "react";
import { PRESSED_IN_GROUP } from "./pressed";
import { recipe } from "./recipe";

/*
 * A 44px tall hit area
 * whose negative margins keep its head row 24px tall, around a 24px bordered mono box that holds
 * the words. The focus ring, the hover and the pressed look are the box's; open, the box takes the cyan border and
 * tint (the open rule follows the hover rule, so its border wins and the hover's colour stays).
 */
const headToggle = recipe({
  base: "group/head -my-2.5 -mr-1 ml-0 grid h-11 flex-none cursor-pointer place-items-center border-0 bg-transparent px-1 py-0 font-mono text-xs whitespace-nowrap text-accent focus-visible:outline-none",
  variants: {},
  defaults: {},
});

const box = recipe({
  base: `flex h-6 items-center border px-2 group-hover/head:text-accent-hover group-focus-visible/head:outline-2 group-focus-visible/head:outline-offset-2 group-focus-visible/head:outline-focus ${PRESSED_IN_GROUP.head}`,
  variants: {
    expanded: {
      false: "border-edge group-hover/head:border-accent-hover",
      true: "border-accent bg-accent-tint",
    },
  },
  defaults: { expanded: "false" },
});

/** The caption look (board 7.6's "OPEN ▾"): the words in the caption's capitals, cyan, with no box; pressed, filled. */
const caption = recipe({
  base: `flex h-6 items-center px-1 uppercase tracking-widest group-hover/head:text-accent-hover group-focus-visible/head:outline-2 group-focus-visible/head:outline-offset-2 group-focus-visible/head:outline-focus ${PRESSED_IN_GROUP.head}`,
  variants: {},
  defaults: {},
});

export type HeadToggleProps = Omit<
  ComponentProps<"button">,
  "className" | "style" | "children" | "type" | "onClick" | "aria-label" | "aria-expanded" | "aria-controls"
> & {
  expanded: boolean;
  onToggle(): void;
  /** Its name: the words may leave out part of it on a phone ("Message gh-101"). */
  "aria-label": string;
  /** The id of the part it opens and shuts. */
  controls: string;
  /** The words in the box. */
  children: ReactNode;
  /** `box` (default): the words in a bordered box; `caption`: in the caption's capitals with no box (board 7.6). */
  look?: "box" | "caption";
};

/**
 * A worded disclosure in a head row (the history's "Message gh-101"): the words sit in the box,
 * unlike `FoldToggle`'s +/− box, and its tall hit area adds no height to the row.
 */
export function HeadToggle({ expanded, onToggle, "aria-label": label, controls, children, look = "box", ...button }: HeadToggleProps) {
  return (
    <button
      type="button"
      {...button}
      aria-expanded={expanded}
      aria-controls={controls}
      aria-label={label}
      className={headToggle()}
      onClick={onToggle}
    >
      <span className={look === "caption" ? caption() : box({ expanded: expanded ? "true" : "false" })}>{children}</span>
    </button>
  );
}
