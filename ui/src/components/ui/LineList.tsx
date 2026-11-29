import { useId, type ComponentProps } from "react";
import { draftBox } from "./draftBox";
import { Label } from "./Label";
import { recipe } from "./recipe";

/**
 * A labelled list of mono lines (board 6.4's fix rounds, user-flow P1 Task 13): its label over the boards'
 * `.draft.mono` box, 4px apart, one line an item, oldest first. The list is named by its label.
 */
const lineList = recipe({
  base: "flex min-w-0 flex-col gap-1",
  variants: {
    // The PR view's grid: across all its columns, under the next move.
    place: { none: "", "pr-view": "col-span-full" },
  },
  defaults: { place: "none" },
});

export type LineListProps = Omit<ComponentProps<"div">, "className" | "style" | "children"> & {
  /** The list's name, shown over it as a `Label`: "Fix rounds · 2". */
  label: string;
  /** Its lines, in order. */
  lines: readonly string[];
  /** `pr-view`: across all columns of the PR view's grid; none by default. */
  place?: "pr-view";
};

/** The labelled list. */
export function LineList({ label, lines, place, ...div }: LineListProps) {
  const id = useId();
  return (
    <div {...div} className={lineList({ place: place ?? "none" })}>
      <Label as="p" id={id} data-part="label">
        {label}
      </Label>
      <ol aria-labelledby={id} className={draftBox({ face: "mono" })}>
        {lines.map((line, index) => (
          // A line may repeat, so its place is part of its key.
          <li key={`${index}:${line}`}>{line}</li>
        ))}
      </ol>
    </div>
  );
}
