import type { ComponentProps } from "react";
import { recipe } from "./recipe";
import { FOCUS_RING } from "./focusRing";
import { PRESSED, PRESSED_IN_GROUP } from "./pressed";
import { useTooltip } from "./Tooltip";

/*
 * A 44px hit area whose
 * negative margins keep its row 24px tall, around a 24px bordered mono box with + or −. The
 * focus ring, the hover and the pressed look are the box's, not the hit area's.
 */
const foldToggle = recipe({
  base: "group/fold cursor-pointer bg-transparent text-accent",
  variants: {
    look: {
      icon: "-my-2.5 -mr-2.5 ml-0 grid size-11 flex-none place-items-center border-0 p-0 focus-visible:outline-none",
      // The help's ? (issue #6): the same 44px hit area, but no bleed past its line's end. It follows words that wrap on
      // a phone, so it can end its section's line, and a hit area past that edge would stick out of the section.
      help: "-my-2.5 ml-0 grid size-11 flex-none place-items-center border-0 p-0 focus-visible:outline-none",
      // The box with its word after it (board 3.9's "Details"): the same 44px hit area, as wide as its word.
      word: "-my-2.5 ml-0 inline-flex min-h-11 flex-none items-center gap-2 border-0 p-0 font-mono text-xs tracking-wider uppercase focus-visible:outline-none",
      link: `self-start border-0 p-0 text-left font-mono text-xs tracking-widest uppercase hover:text-accent-hover ${PRESSED.accent} ${FOCUS_RING} max-wide:inline-flex max-wide:min-h-11 max-wide:min-w-11 max-wide:items-center`,
      // Board U1-B's `.chip` button: at its line's end, cyan edge and words, tinted while open; 44px tall on a phone.
      chip: `ml-auto inline-flex flex-none items-center gap-1.5 border border-accent px-2 py-0.75 font-mono text-xs tracking-wider whitespace-nowrap uppercase hover:border-accent-hover hover:text-accent-hover aria-expanded:bg-accent-tint ${PRESSED.accent} ${FOCUS_RING} max-wide:min-h-11`,
    },
  },
  defaults: { look: "icon" },
});

/** The +/− box, which carries the toggle's focus ring. */
const BOX = `grid size-6 place-items-center border border-edge font-mono text-base leading-none group-hover/fold:border-accent-hover group-hover/fold:text-accent-hover ${PRESSED_IN_GROUP.fold} group-focus-visible/fold:outline-2 group-focus-visible/fold:outline-offset-2 group-focus-visible/fold:outline-focus`;

/** The help's box (issue #6): the fold's box with a ?, in the accent and tinted while its help is open. */
const HELP_BOX = `${BOX} group-aria-expanded/fold:border-accent group-aria-expanded/fold:bg-accent-tint group-aria-expanded/fold:text-accent`;

export type FoldToggleProps = Omit<
  ComponentProps<"button">,
  "className" | "style" | "children" | "type" | "onClick" | "aria-label" | "aria-expanded" | "aria-controls"
> & {
  expanded: boolean;
  onToggle(): void;
  /** Its name, as it says what a press does ("Show history"): the box shows only + or −. */
  label: string;
  /** The id of the part it opens and folds. */
  controls: string;
  /** A word shown after the box (board 3.9's "Details"); `label` stays its name. None: the box alone. */
  word?: string;
};

/** The +/− box that opens and folds a part (the history's lines), named by `label`, with its `word` after it when given. */
function FoldToggleRoot({ expanded, onToggle, label, controls, word, ...button }: FoldToggleProps) {
  // Icon-only, so its name shows as a tooltip, as an `IconButton`'s (spec item 11).
  const { trigger, tooltip } = useTooltip<HTMLButtonElement>(label, { ...button, "aria-label": label });
  return (
    <>
      <button
        type="button"
        {...button}
        {...trigger}
        aria-expanded={expanded}
        aria-controls={controls}
        aria-label={label}
        className={foldToggle({ look: word === undefined ? "icon" : "word" })}
        onClick={onToggle}
      >
        <span className={BOX} aria-hidden="true">
          {expanded ? "−" : "+"}
        </span>
        {word === undefined ? null : <span aria-hidden="true">{word}</span>}
      </button>
      {tooltip}
    </>
  );
}

/**
 * A link's words that open and fold a part (board 6.2's "Show the files", `.lbl.cy`): no box, the words the
 * name, and they say what a press does, so the caller changes them ("Hide the files"). The board's mono link
 * look (`TextLink` `label`), as a button: it opens nothing outside the HUD.
 */
function FoldToggleLink({ expanded, onToggle, label, controls, ...button }: FoldToggleProps) {
  return (
    <button
      type="button"
      {...button}
      aria-expanded={expanded}
      aria-controls={controls}
      className={foldToggle({ look: "link" })}
      onClick={onToggle}
    >
      {label}
    </button>
  );
}

/**
 * A chip at its line's end that opens and folds a part (Decision D9 U1 B: the PR view's "2 fix rounds" by the next
 * move): its words are its name and stay; a mark after them, hidden from a screen reader, says ▾ folded and ▴ open.
 */
function FoldToggleChip({ expanded, onToggle, label, controls, ...button }: FoldToggleProps) {
  return (
    <button
      type="button"
      {...button}
      aria-expanded={expanded}
      aria-controls={controls}
      className={foldToggle({ look: "chip" })}
      onClick={onToggle}
    >
      {label}
      <span aria-hidden="true">{expanded ? "▴" : "▾"}</span>
    </button>
  );
}

/**
 * The ? box that opens and folds a part's help (issue #6, `useHelp`): the icon toggle's 44px hit area (kept inside its
 * line: no bleed past the line's end) and 24px box, a ? in it whatever its state, the box in the accent and tinted while the help is open; named by `label` ("About Parts"),
 * which is its tooltip too.
 */
function FoldToggleHelp({ expanded, onToggle, label, controls, ...button }: Omit<FoldToggleProps, "word">) {
  const { trigger, tooltip } = useTooltip<HTMLButtonElement>(label, { ...button, "aria-label": label });
  return (
    <>
      <button
        type="button"
        {...button}
        {...trigger}
        aria-expanded={expanded}
        aria-controls={controls}
        aria-label={label}
        className={foldToggle({ look: "help" })}
        onClick={onToggle}
      >
        <span className={HELP_BOX} aria-hidden="true">
          ?
        </span>
      </button>
      {tooltip}
    </>
  );
}

/**
 * `FoldToggle` is the icon-only box; `FoldToggle.Link` is its words alone; `FoldToggle.Chip` its words in a chip;
 * `FoldToggle.Help` the ? box of a part's help.
 */
export const FoldToggle = Object.assign(FoldToggleRoot, { Link: FoldToggleLink, Chip: FoldToggleChip, Help: FoldToggleHelp });
