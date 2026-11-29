import type { ComponentProps, ReactNode } from "react";
import { recipe } from "./recipe";

export type EntryListProps = Omit<ComponentProps<"ul">, "className" | "style">;

/**
 * A list of entries, each a command or a path in the mono face and, at its end, what is true of it (a source chip,
 * a Remove button): board 5.10's "Always allowed in …" rows. A 1px edge rule above each row; the words wrap anywhere,
 * so a long command stays in its pane, and the chip and the buttons wrap under it on a short line. The list is named by `aria-label` or `aria-labelledby`.
 */
function EntryListRoot(props: EntryListProps) {
  return <ul {...props} className="m-0 flex list-none flex-col p-0" />;
}

export type EntryListItemProps = {
  /** The entry: its words in the mono face. */
  text: string;
  /** What is true of it, at the row's end. */
  children?: ReactNode;
  /** `add`: an entry the user may add, led by the accent's `+` (board 3.1's ssh config aliases), a sign only, unread. */
  sign?: "add";
  /** The caller's hooks (`data-entry`), on the row. */
  [data: `data-${string}`]: string | undefined;
};

/** One row of an `EntryList`: its words, then its chip. */
function EntryListItem({ text, children, sign, ...data }: EntryListItemProps) {
  return (
    <li {...data} className="flex flex-wrap items-center gap-x-3 gap-y-1 border-t border-edge py-1.5 first:border-t-0 first:pt-0">
      {sign === "add" ? (
        <span data-part="entry-sign" aria-hidden="true" className="w-4 text-center font-mono text-sm text-accent">
          +
        </span>
      ) : null}
      <span data-part="entry-text" className="min-w-0 flex-1 basis-40 font-mono text-sm [overflow-wrap:anywhere]">
        {text}
      </span>
      {children}
    </li>
  );
}

export type EntryListFramedProps = {
  /** Its place in the list, shown first. */
  number: string;
  /** The entry's words; a long one wraps, never cut (a phone has no tooltip). */
  text: string;
  /** `text` (default): a name in the text face; `code`: a command, in mono (Ruling R50 of P4). */
  face?: "text" | "code";
  /** A short line under the words, in the same row (where a reviewer's CLI is found). */
  note?: ReactNode;
  /** At the row's right: one state or source chip and one action. */
  children?: ReactNode;
  /** The caller's hooks (`data-reviewer`), on the row. */
  [data: `data-${string}`]: string | undefined;
};

/**
 * One framed row of an `EntryList` (board 3.6's reviewers, Ruling R44): the number, the words with an optional note
 * under them, and at the right one chip and one action, every row the same shape. The frames join. The words wrap
 * rather than cut: a cut text needs a touch path, which a tooltip is not (the parity sweep).
 */
const framedText = recipe({ base: "text-sm [overflow-wrap:anywhere]", variants: { face: { text: "font-body", code: "font-mono" } }, defaults: { face: "text" } });

function EntryListFramed({ number, text, face = "text", note, children, ...data }: EntryListFramedProps) {
  return (
    <li {...data} className="-mt-px flex min-h-11 items-center gap-3 border border-edge px-3 py-1.5 first:mt-0">
      <span data-part="entry-number" className="flex-none font-mono text-xs text-fg-muted">
        {number}
      </span>
      <span className="flex min-w-0 flex-1 flex-col">
        <span data-part="entry-text" className={framedText({ face })}>
          {text}
        </span>
        {note}
      </span>
      <span data-part="entry-end" className="flex flex-none items-center gap-2">
        {children}
      </span>
    </li>
  );
}

export const EntryList = Object.assign(EntryListRoot, { Item: EntryListItem, Framed: EntryListFramed });
