import type { ComponentProps, KeyboardEvent, ReactNode, Ref } from "react";
import { FOCUS_RING_INSET } from "./focusRing";
import { PRESSED } from "./pressed";
import { recipe } from "./recipe";

/*
 * The Review desk's list (boards R.3 and R.4): a bordered column of ruled parts, each led by a section line on the
 * panel's ground (FAST LANE · 7, ONE AT A TIME · 20, the folding AFTER YOUR ANSWER · 10), then its rows. A desktop row
 * is three columns (the title over its facts line, the word, the buttons); a phone row stacks the title and its line
 * beside the word, the buttons under. The row whose card shows is tinted gold with a gold edge at its start.
 */

const list = recipe({ base: "flex min-h-0 flex-col border border-edge", variants: {}, defaults: {} });

const section = recipe({
  base: "flex min-h-10 w-full items-center gap-3 border-0 border-b border-edge bg-surface-panel px-3 py-1.5 text-left text-fg",
  variants: {
    look: { plain: "", fold: `cursor-pointer hover:bg-pressed-tint max-wide:min-h-11 ${PRESSED.tint} ${FOCUS_RING_INSET}` },
  },
  defaults: { look: "plain" },
});

const sectionLabel = "font-mono text-xs tracking-widest text-fg uppercase max-wide:text-sm/[inherit]";

const note = recipe({ base: "text-xs/[inherit] max-wide:hidden", variants: { tone: { muted: "text-fg-muted", attention: "text-attention" } }, defaults: { tone: "muted" } });

const row = recipe({
  base: "border-b border-edge text-sm/[normal] data-focused:bg-attention-tint data-focused:shadow-[inset_3px_0_0_var(--color-attention)] wide:grid wide:min-h-12 wide:grid-cols-[minmax(0,1fr)_--spacing(54)_minmax(--spacing(14),auto)] wide:items-center wide:gap-2.5 wide:px-3 wide:py-1 max-wide:flex max-wide:flex-col max-wide:gap-1.5 max-wide:px-2.5 max-wide:py-2",
  variants: {},
  defaults: {},
});

const main = recipe({
  base: "min-w-0 text-left text-fg",
  variants: {
    press: { none: "", button: `cursor-pointer border-0 bg-transparent p-0 max-wide:min-h-11 ${FOCUS_RING_INSET}` },
  },
  defaults: { press: "none" },
});

const line = "text-xs/[inherit] text-fg-muted";

const more = "px-3 py-1.5 text-xs/[inherit] text-fg-muted";

export type DeskListProps = Omit<ComponentProps<"section">, "className" | "style"> & {
  "aria-label": string;
  ref?: Ref<HTMLElement>;
};

/** The desk's bordered column; its parts and rows are its children. Keys go through `onKeyDown` (arrows, Space). */
function DeskListRoot({ ref, ...section }: DeskListProps) {
  return <section ref={ref} {...section} className={list()} />;
}

/** A line over the parts: "Reading 26 of 27" and "Open cards on: Sprint · 2", ruled under. */
function DeskListTop({ children }: { children: ReactNode }) {
  return <div className="flex min-h-9.5 items-center gap-2.5 border-b border-edge px-3 py-2">{children}</div>;
}

/**
 * A part's line: its name and count, a note (desktop only; `attention`, gold: what the user's last press came to,
 * board R.7's "5 approved, 2 failed."), and an action at its end (APPROVE n).
 */
function DeskListSection({ label, note: words, noteTone = "muted", action }: { label: string; note?: string; noteTone?: "muted" | "attention"; action?: ReactNode }) {
  return (
    <div className={section()} data-part="desk-section">
      <span className={sectionLabel}>{label}</span>
      {words ? <span className={note({ tone: noteTone })}>{words}</span> : null}
      <span className="flex-1" />
      {action}
    </div>
  );
}

/** A part that folds (AFTER YOUR ANSWER · n): its whole line is the toggle, a chevron first. */
function DeskListFold({ label, note: words, expanded, onToggle, controls }: { label: string; note?: string; expanded: boolean; onToggle(): void; controls: string }) {
  return (
    <button type="button" className={section({ look: "fold" })} aria-expanded={expanded} aria-controls={controls} onClick={onToggle} data-part="desk-fold">
      <svg className="size-3.5 flex-none text-accent" viewBox="0 0 14 14" aria-hidden="true">
        <path d={expanded ? "M3 5l4 4 4-4" : "M5 3l4 4-4 4"} fill="none" stroke="currentColor" strokeWidth="1.6" />
      </svg>
      <span className={sectionLabel}>{label}</span>
      {words ? <span className={note()}>{words}</span> : null}
    </button>
  );
}

export type DeskListRowProps = {
  /** Its card shows in the column: the gold tint and edge. */
  focused?: boolean;
  /** Its title; `place` after it, muted ("· web-app #415"). */
  title: string;
  place: string;
  /** The desktop's facts line. */
  line: ReactNode;
  /** The phone's line under the title. */
  phoneLine: ReactNode;
  /** Its word chip; none on a lane row (the desktop keeps the column). */
  word?: ReactNode;
  /** Its buttons. */
  actions?: ReactNode;
  /** A press on the title and line: brings the row's card up. None: they are words, no control. */
  onPress?: () => void;
  /** The press's name ("Show the card of web-app #91"). */
  pressLabel?: string;
  onKeyDown?: (event: KeyboardEvent<HTMLLIElement>) => void;
  "data-item"?: string;
};

/** One row of the desk. */
function DeskListRow({ focused = false, title, place, line: words, phoneLine, word, actions, onPress, pressLabel, onKeyDown, "data-item": item }: DeskListRowProps) {
  const body = (
    <>
      <span className="block">
        {title} <span className="text-fg-muted max-wide:hidden">· {place}</span>
      </span>
      <span className={`block max-wide:hidden ${line}`}>{words}</span>
      <span className={`block wide:hidden ${line}`}>{phoneLine}</span>
    </>
  );
  return (
    <li className={row()} data-part="desk-row" data-item={item} data-focused={focused ? "" : undefined} onKeyDown={onKeyDown}>
      <div className="flex min-w-0 items-start gap-2.5 wide:contents">
        {onPress ? (
          <button type="button" className={`${main({ press: "button" })} flex-1`} aria-label={pressLabel} onClick={onPress} data-action="desk-row">
            {body}
          </button>
        ) : (
          <div className={`${main()} flex-1`}>{body}</div>
        )}
        <span className="flex-none wide:justify-self-start">{word}</span>
      </div>
      <span className="flex gap-2 wide:justify-end">{actions}</span>
    </li>
  );
}

/** The rows of a part. */
function DeskListRows({ id, children }: { id?: string; children: ReactNode }) {
  return (
    <ul id={id} className="m-0 list-none p-0">
      {children}
    </ul>
  );
}

/** A muted line after a part's rows ("+ 16 more, oldest first"), or its toggle as the child. */
function DeskListMore({ children }: { children: ReactNode }) {
  return <div className={more}>{children}</div>;
}

/** The keys line at the list's foot (desktop only). */
function DeskListKeys({ children }: { children: ReactNode }) {
  return <p className="m-0 mt-auto border-t border-edge px-3 py-2 font-mono text-xs tracking-widest text-fg-muted uppercase max-wide:hidden">{children}</p>;
}

export const DeskList = Object.assign(DeskListRoot, {
  Top: DeskListTop,
  Section: DeskListSection,
  Fold: DeskListFold,
  Rows: DeskListRows,
  Row: DeskListRow,
  More: DeskListMore,
  Keys: DeskListKeys,
});
