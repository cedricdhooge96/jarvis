import { useId, type ReactNode } from "react";
import { PRESSED } from "./pressed";
import { recipe } from "./recipe";
import { tickBox, tickInput } from "./tickBox";

/** The chips' row: they wrap on a narrow screen. */
const row = recipe({ base: "m-0 flex list-none flex-wrap items-center gap-1.5 p-0", variants: {}, defaults: {} });

/**
 * One chip (board 3.4's machine of a repository): a box edged in the line colour, the drawn check box, its name and
 * a muted note after it; ticked, the accent's edge on the accent's tint (board 0.1: cyan, Jarvis acts there once the
 * user said so). The whole chip is the box's label: 32px tall, 44px on a phone.
 */
const chip = recipe({
  base: `relative flex min-h-8 cursor-pointer flex-wrap items-center gap-x-1.5 border px-2 py-1 text-xs [overflow-wrap:anywhere] max-wide:min-h-11 max-wide:text-sm/[inherit] ${PRESSED.tint}`,
  variants: {
    state: { ticked: "border-accent bg-accent-tint text-fg", unticked: "border-edge text-fg-muted" },
  },
  defaults: { state: "unticked" },
});

/** The words at the line's end: pushed to its end, wrapping under the chips on a short line. */
const endSlot = recipe({ base: "ml-auto", variants: {}, defaults: {} });

/** A chip's note: muted, smaller than its name. */
const note = recipe({ base: "text-fg-muted", variants: {}, defaults: {} });

export type TickChip = {
  /** The chip's value and its `data-machine`. */
  value: string;
  label: string;
  ticked: boolean;
  /** A muted line after the name ("no clone: Jarvis clones it when you tick"); none by default. */
  note?: string | null;
};

export type TickChipsProps = {
  /** What the chips are, which names the group ("Machines for acme/demo"). */
  label: string;
  chips: readonly TickChip[];
  /** A press: the chip's value and whether it is ticked now. */
  onToggle(value: string, ticked: boolean): void;
  /** Each check box's `data-action` (the e2e harness's `tie-machine`). */
  action?: string;
  /** Words at the line's end, after the chips (board 3.4's "order: …"); none by default. */
  end?: ReactNode;
};

/**
 * A few things to tick, as chips on one line (board 3.4's machines of a repository): each its own check box and tab
 * stop, with `aria-checked` said aloud, which the app's harness reads. Where `TickList` is rows and `ToggleChips` a
 * value on or off with no box, these are ticks with a note each.
 */
export function TickChips({ label, chips, onToggle, action, end }: TickChipsProps) {
  const id = useId();
  return (
    <ul aria-label={label} className={row()}>
      {chips.map((each, index) => (
        <li key={each.value} data-machine={each.value}>
          <label htmlFor={`${id}-${index}`} className={chip({ state: each.ticked ? "ticked" : "unticked" })}>
            <input
              id={`${id}-${index}`}
              type="checkbox"
              className={tickInput()}
              checked={each.ticked}
              aria-checked={each.ticked}
              data-action={action}
              onChange={(event) => onToggle(each.value, event.target.checked)}
            />
            <span className={tickBox()} aria-hidden="true" />
            <span>{each.label}</span>
            {each.note ? <span className={note()}>{each.note}</span> : null}
          </label>
        </li>
      ))}
      {end === undefined ? null : <li className={endSlot()}>{end}</li>}
    </ul>
  );
}
