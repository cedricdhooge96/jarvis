import type { ComponentProps } from "react";
import { FOCUS_RING } from "./focusRing";
import { PRESSED } from "./pressed";
import { recipe } from "./recipe";

/**
 * Board 6.3's `.chip` as a button that opens and folds a part: 11px mono capitals in a bordered box at its line's height
 * (44px tall on a phone), a mark after the words. `live` is the plain chip (`.chip.n`: muted words on the line's edge;
 * cyan while open), `done` the done batch's (`.chip.ok`: green words and edge on the success ground, D9).
 */
const chipToggle = recipe({
  base: `inline-flex max-w-full cursor-pointer items-center gap-1.5 border px-2 py-0.75 text-left font-mono text-xs tracking-wider uppercase max-wide:min-h-11 ${FOCUS_RING}`,
  variants: {
    tone: {
      live: `border-edge bg-transparent text-fg-muted hover:border-accent-dim hover:text-fg aria-expanded:border-accent aria-expanded:text-accent ${PRESSED.accent}`,
      done: `border-success bg-success-tint text-success hover:border-fg ${PRESSED.success}`,
    },
  },
  defaults: { tone: "live" },
});

export type ChipToggleProps = Omit<ComponentProps<"button">, "className" | "style" | "children" | "type" | "onClick" | "aria-expanded" | "aria-controls"> & {
  /** `done`: green, its batch is done (D9). */
  tone: "live" | "done";
  expanded: boolean;
  onToggle(): void;
  /** Its words, which are its name and stay: a press says ▾ folded, ▴ open beside them, hidden from a screen reader. */
  label: string;
  /** The id of the part it opens and folds. */
  controls: string;
};

/**
 * A chip that opens and folds a part of its own (the Batches list's batch chips, each opening that batch's menu or its
 * report: Ruling R19, D9). `FoldToggle.Chip` is the PR view's cyan chip at its line's end; this one stands among others.
 */
export function ChipToggle({ tone, expanded, onToggle, label, controls, ...button }: ChipToggleProps) {
  return (
    <button type="button" {...button} aria-expanded={expanded} aria-controls={controls} data-tone={tone} className={chipToggle({ tone })} onClick={onToggle}>
      <span className="min-w-0 [overflow-wrap:anywhere]">{label}</span>
      <span aria-hidden="true">{expanded ? "▴" : "▾"}</span>
    </button>
  );
}
