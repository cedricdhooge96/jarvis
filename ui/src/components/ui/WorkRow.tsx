import { useId, type ComponentProps, type ReactNode } from "react";
import { chipBox } from "./chipBox";
import { Label } from "./Label";
import { recipe } from "./recipe";

/*
 * Board 4.1's "Jarvis understood" rows: one bordered row on the panel's ground per piece of work the HUD read, a mark
 * at its start (✓ success, ? attention, ✗ danger, each with its hidden word: never colour alone), then its parts in a
 * line that wraps on a phone.
 */
const row = recipe({
  base: "flex min-h-11 flex-wrap items-center gap-x-2.5 gap-y-1 border border-edge bg-surface-panel px-2.5 py-1.5 text-sm [overflow-wrap:anywhere]",
  variants: {},
  defaults: {},
});

const mark = recipe({
  base: "shrink-0 font-mono",
  variants: { tone: { ok: "text-success", ask: "text-attention", bad: "text-danger" } },
  defaults: { tone: "ok" },
});

const MARKS = {
  ok: { sign: "✓", word: "understood" },
  ask: { sign: "?", word: "needs you" },
  bad: { sign: "✗", word: "not understood" },
} as const;

export type WorkRowListProps = Omit<ComponentProps<"div">, "className" | "style" | "children"> & {
  /** The caption over the rows, which names the list: "Jarvis understood". */
  label: string;
  children: ReactNode;
};

/** The rows under their caption, 6px apart. */
function WorkRowList({ label, children, ...div }: WorkRowListProps) {
  const id = useId();
  return (
    <div {...div} className="flex min-w-0 flex-col gap-1.5">
      <Label as="p" id={id}>
        {label}
      </Label>
      <ul aria-labelledby={id} className="m-0 flex list-none flex-col gap-1.5 p-0">
        {children}
      </ul>
    </div>
  );
}

export type WorkRowProps = Omit<ComponentProps<"li">, "className" | "style"> & {
  /** `ok`: understood; `ask`: it waits on the user (a repository to connect); `bad`: a line that names no work. */
  mark: keyof typeof MARKS;
};

/** One row: its mark, then its parts. */
function WorkRowRoot({ mark: tone, children, ...li }: WorkRowProps) {
  return (
    <li {...li} className={row()}>
      <span className={mark({ tone })} aria-hidden="true">
        {MARKS[tone].sign}
      </span>
      <span className="sr-only">{MARKS[tone].word}</span>
      {children}
    </li>
  );
}

/** The work's number, in the body's bold: "#102". */
function WorkRowName({ children }: { children: ReactNode }) {
  return <b className="font-semibold">{children}</b>;
}

/** Its words, taking the room the line leaves: the title, or why the line is not understood. */
function WorkRowText({ children }: { children?: ReactNode }) {
  return <span className="min-w-0 flex-1 basis-32">{children}</span>;
}

/** A short fact in the plain chip at its line's height, no touch target: the flow. */
function WorkRowChip({ children }: { children: ReactNode }) {
  return <span className={chipBox({ look: "line", size: "inline" })}>{children}</span>;
}

/** The repository as a neutral tag, muted capitals at its line's height (board 4.1's "ACME/DEMO", parity U8). */
function WorkRowTag({ children }: { children: ReactNode }) {
  return <span className={chipBox({ look: "tag", size: "inline" })}>{children}</span>;
}

/** A caption before a chip: "flow". */
function WorkRowCaption({ children }: { children: ReactNode }) {
  return <Label>{children}</Label>;
}

/** Where a value comes from, muted, at the line's end: "proposed", "label bug", "your pick" (Ruling R48). */
function WorkRowNote({ children }: { children: ReactNode }) {
  return (
    <span data-part="note" className="text-xs text-fg-muted">
      {children}
    </span>
  );
}

/** Board 4.1's understood rows: `WorkRow.List` around `WorkRow`s, each of `Name`, `Text`, `Tag`, `Chip`, `Caption`, `Note` and a control. */
export const WorkRow = Object.assign(WorkRowRoot, {
  List: WorkRowList,
  Name: WorkRowName,
  Text: WorkRowText,
  Tag: WorkRowTag,
  Chip: WorkRowChip,
  Caption: WorkRowCaption,
  Note: WorkRowNote,
});
