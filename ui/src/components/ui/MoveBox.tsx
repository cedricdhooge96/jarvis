import type { ComponentProps } from "react";
import { recipe } from "./recipe";

/**
 * Board 6.4's next-move box: a row of words (the label, the owner's chip, the sentence) in a 1px box in the
 * waiting-on-others colour, 8px by 10px in, 10px gaps, wrapping on a narrow column (user-flow Task 19).
 */
const moveBox = recipe({
  base: "flex flex-wrap items-center gap-2.5 text-sm",
  variants: {
    // `bare`: the sentence alone when the move has no owner (a merged PR, gates not read yet).
    look: { boxed: "border border-state-others-ring px-2.5 py-2", bare: "" },
    // The PR view's grid: across all its columns, under the ring and the lines.
    place: { none: "", "pr-view": "col-span-full" },
  },
  defaults: { look: "boxed", place: "none" },
});

export type MoveBoxProps = Omit<ComponentProps<"div">, "className" | "style"> & {
  /** `boxed` (default), or `bare`: no edge and no inset, for a move with no owner. */
  look?: "boxed" | "bare";
  /** `pr-view`: across all columns of the PR view's grid; none by default. */
  place?: "pr-view";
};

/** The next-move box. */
export function MoveBox({ look, place, ...div }: MoveBoxProps) {
  return <div {...div} className={moveBox({ look, place: place ?? "none" })} />;
}
