import { useId, type ComponentProps, type ReactNode } from "react";
import { PRESSED } from "./pressed";
import { recipe } from "./recipe";
import { tickBox, tickInput } from "./tickBox";

/**
 * The card: a bordered panel on the panel colour. `ticked` wears the accent's edge (board 3.1's ticked machine);
 * `unticked` the edge colour, and its name goes muted: the board's dimmed machine, but never by opacity, so every
 * word keeps 4.5:1 (board 0.1).
 */
const card = recipe({
  base: "flex min-w-0 flex-col gap-1 border bg-surface-panel p-3.5 text-sm",
  variants: {
    tone: { ticked: "border-accent", unticked: "border-edge" },
  },
  defaults: { tone: "unticked" },
});

/**
 * The `row` frame (board 3.4's repository rows inside one pane): no box of its own, an edge rule above it, the same
 * head and parts. Ticked or not, only its name's colour says it.
 */
const rowFrame = recipe({
  base: "flex min-w-0 flex-col gap-1.5 border-t border-edge py-2.5 text-sm",
  variants: {},
  defaults: {},
});

/** The head: the whole line is the box's label, so a press anywhere on it ticks; 36px tall, 44px on a phone. */
const head = recipe({
  base: `relative flex min-h-9 cursor-pointer flex-wrap items-center gap-x-2.5 gap-y-1 pb-1.5 [overflow-wrap:anywhere] max-wide:min-h-11 ${PRESSED.tint}`,
  variants: {},
  defaults: {},
});
/** The name: the text colour on a ticked card, muted on an unticked one (still 4.5:1). */
const name = recipe({ base: "min-w-0 text-base font-semibold", variants: { tone: { ticked: "text-fg", unticked: "text-fg-muted" } }, defaults: { tone: "unticked" } });
const facts = recipe({
  base: "min-w-0 text-fg-muted",
  variants: {},
  defaults: {},
});
/** The tick's words at the line's end, mono capitals, muted. */
const tickWords = recipe({
  base: "ml-auto font-mono text-xs tracking-widest text-fg-muted uppercase max-wide:text-sm/[inherit]",
  variants: {},
  defaults: {},
});
/** A line under the card's rows: board 3.1's `.ev`, small and muted. */
const note = recipe({
  base: "text-xs text-fg-muted [overflow-wrap:anywhere] max-wide:text-sm/[inherit]",
  variants: {},
  defaults: {},
});

export type TickCardProps = Omit<ComponentProps<"div">, "className" | "style"> & {
  /** Whether the card's tick is on: its edge follows it. */
  ticked: boolean;
  /** `card` (default): a box of its own in a list; `row`: a ruled row inside one pane (board 3.4). */
  frame?: "card" | "row";
};

/** One card of a list to tick (a `Pane.List`): `TickCard.Head`, then its rows, then its `TickCard.Note`s. */
function TickCardRoot({ ticked, frame = "card", children, ...div }: TickCardProps) {
  return (
    <li className="min-w-0">
      <div {...div} className={frame === "row" ? rowFrame() : card({ tone: ticked ? "ticked" : "unticked" })}>
        {children}
      </div>
    </li>
  );
}

export type TickCardHeadProps = {
  /** The box's accessible name: what the tick means for this card ("Agents may run on This machine"). */
  label: string;
  checked: boolean;
  /** A press: whether it is ticked now. The caller decides what a press does (a send, or a staged pick). */
  onChange(ticked: boolean): void;
  /** The box reads only (a remote device's Settings): it shows the tick and takes no press. */
  disabled?: boolean;
  name: string;
  /** Muted words after the name: its place ("WSL · Ubuntu-24.04"). */
  facts?: string;
  /** The tick's words at the line's end ("agents may run here"); none by default. */
  tick?: string;
  /** A chip after the tick's words ("Found by Jarvis"). */
  chip?: ReactNode;
  /** The check box's hooks. */
  "data-part"?: string;
  "data-action"?: string;
};

/** The card's line: the drawn box, the name, its facts, the tick's words and a chip; one check box under all of it. */
function TickCardHead({ label, checked, onChange, disabled, name: shown, facts: place, tick, chip, "data-part": part, "data-action": action }: TickCardHeadProps) {
  const id = useId();
  return (
    <label htmlFor={id} className={head()}>
      <input id={id} type="checkbox" aria-label={label} className={tickInput()} checked={checked} disabled={disabled} data-part={part} data-action={action} onChange={(event) => onChange(event.target.checked)} />
      <span className={tickBox()} aria-hidden="true" />
      <span className={name({ tone: checked ? "ticked" : "unticked" })}>{shown}</span>
      {place ? <span className={facts()}>{`· ${place}`}</span> : null}
      {tick ? <span className={tickWords()}>{tick}</span> : null}
      {chip}
    </label>
  );
}

function TickCardNote(props: Omit<ComponentProps<"p">, "className" | "style">) {
  return <p {...props} className={note()} />;
}

/** Board 3.9's two columns under a ruled edge (a machine's steppers, its room line beside them); one under the other on a phone. */
const COLUMNS = "grid min-w-0 grid-cols-1 gap-x-5 gap-y-2 border-t border-edge pt-2 wide:grid-cols-2";
/** A column: its parts 6px apart (board 3.9). */
const COLUMN = "flex min-w-0 flex-col gap-1.5";

function TickCardColumns(props: Omit<ComponentProps<"div">, "className" | "style">) {
  return <div {...props} className={COLUMNS} />;
}

function TickCardColumn(props: Omit<ComponentProps<"div">, "className" | "style">) {
  return <div {...props} className={COLUMN} />;
}

/**
 * A card to tick (board 3.1's machine card, user-flow P5 Task 7): a head line that is one check box (`.Head`), the
 * card's own rows as children, its two columns under a rule (`.Columns` of `.Column`, board 3.9), and its small lines
 * (`.Note`). Ticked, the accent's edge; unticked, dimmed. Neither
 * `TickList` (rows of words only) nor `HostCard` (a fold, no tick) carries it.
 */
export const TickCard = Object.assign(TickCardRoot, {
  Head: TickCardHead,
  Note: TickCardNote,
  Columns: TickCardColumns,
  Column: TickCardColumn,
});
