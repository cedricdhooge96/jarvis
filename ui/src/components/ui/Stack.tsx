import type { ComponentProps } from "react";
import { recipe } from "./recipe";

/** A column of parts, its own width at most (`min-w-0`: a long word wraps inside it, never widens its parent). */
const stack = recipe({
  base: "flex min-w-0 flex-col",
  variants: {
    gap: { none: "", tight: "gap-1", normal: "gap-2", loose: "gap-3" },
    // `row`: a setting row's own inset and spacing, for lines under a `SettingRow` (board 3.11's frame, parity M8).
    inset: { none: "", row: "px-3 py-2.5" },
  },
  defaults: { gap: "none", inset: "none" },
});

export type StackProps = Omit<ComponentProps<"div">, "className" | "style"> & {
  /** The space between the parts: none (default), `tight` (4px), `normal` (8px), `loose` (12px). */
  gap?: "none" | "tight" | "normal" | "loose";
  /** `none` (default), or `row`: a setting row's inset, so its lines start at the row's left edge. */
  inset?: "none" | "row";
};

/** A vertical run of parts with one gap between them: the layout a section's editor, list and note share. */
export function Stack({ gap = "none", inset = "none", ...div }: StackProps) {
  return <div {...div} className={stack({ gap, inset })} />;
}

/**
 * A row of parts that wraps and centres them on its line, 8px apart: a few chips or buttons side by side. `spaced`: 16px
 * between the parts of a line (board 3.6's tools row of links, user-flow P4 Task 15), its lines 8px apart.
 */
const cluster = recipe({
  base: "flex flex-wrap items-center",
  variants: { look: { packed: "gap-2", spaced: "gap-x-4 gap-y-2", ruled: "min-w-0 gap-2 border-t border-edge pt-2.5" } },
  defaults: { look: "packed" },
});

export type ClusterProps = Omit<ComponentProps<"div">, "className" | "style"> & {
  /** `packed` (default) 8px apart; `spaced` 16px between the parts of a line; `ruled` packed under an edge rule (board 3.4's clone folder line, P5 Task 9). */
  look?: "packed" | "spaced" | "ruled";
};

/** A wrapping row of small parts (chips, buttons). */
export function Cluster({ look = "packed", ...div }: ClusterProps) {
  return <div {...div} className={cluster({ look })} />;
}
