import { useId } from "react";
import { PRESSED } from "./pressed";
import { recipe } from "./recipe";
import { TextLink } from "./TextLink";
import { tickBox as box, tickInput as input } from "./tickBox";

/** The list: its rows one under the other, an edge rule above each (board 4.1's Pick issues). */
const list = recipe({ base: "m-0 flex list-none flex-col p-0", variants: {}, defaults: {} });

/** One row: the whole row is the box's label, so a press anywhere on it ticks; 36px tall, 44px on a phone. */
const row = recipe({
  base: `relative flex min-h-9 cursor-pointer items-center gap-2.5 border-t border-edge py-1.5 text-sm [overflow-wrap:anywhere] max-wide:min-h-11 ${PRESSED.tint}`,
  variants: {},
  defaults: {},
});

/** A row already done: no box and no press, its words and then its link, in the muted colour; as tall as a row to tick. */
const doneRow = recipe({
  base: "flex min-h-9 flex-wrap items-center gap-x-2 border-t border-edge py-1.5 text-sm text-fg-muted [overflow-wrap:anywhere] max-wide:min-h-11",
  variants: {},
  defaults: {},
});

export type TickListItem = {
  value: string;
  label: string;
  /** The row is done (a REPORT card's next step made into an issue): no box, its words then this link; a null `href`, words only. */
  done?: { link: string; href: string | null };
};

export type TickListProps = {
  /** What the rows are, which names the list (shown to assistive technology only: a caption above names it on screen). */
  label: string;
  items: readonly TickListItem[];
  /** The ticked values. */
  values: ReadonlySet<string>;
  /** A press: the value and whether it is ticked now. */
  onToggle(value: string, ticked: boolean): void;
  /** The rows' `data-part`. */
  "data-part"?: string;
};

/** A list of rows to tick (board 4.1's issues): each a check box and its words, each its own tab stop; a done row shows its link in place of the box. */
export function TickList({ label, items, values, onToggle, "data-part": part }: TickListProps) {
  const id = useId();
  return (
    <ul aria-label={label} className={list()} data-part={part}>
      {items.map((each, index) => (
        <li key={each.value}>
          {each.done ? (
            <span className={doneRow()} data-done={each.value}>
              {each.label}
              {each.done.href === null ? <span>{each.done.link}</span> : <TextLink href={each.done.href}>{each.done.link}</TextLink>}
            </span>
          ) : (
            <label htmlFor={`${id}-${index}`} className={row()}>
              <input
                id={`${id}-${index}`}
                type="checkbox"
                className={input()}
                checked={values.has(each.value)}
                data-value={each.value}
                onChange={(event) => onToggle(each.value, event.target.checked)}
              />
              <span className={box()} aria-hidden="true" />
              {each.label}
            </label>
          )}
        </li>
      ))}
    </ul>
  );
}
