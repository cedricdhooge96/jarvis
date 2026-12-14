import type { Tone } from "../../model/types";

/** How one tone shows in each place a tone shows. */
type ToneLook = {
  /** Words in running text (`Ink`). */
  text: string;
  /** A chip's tint and word (`OwnerChip`, `StateChip`). */
  chip: string;
};

/**
 * The one map from a tone (a meaning the model gives) to its semantic utilities (Ruling 19e).
 * Every value is a complete static string of semantic tokens from `index.css`, so Tailwind's
 * scanner finds each class whole, and changing what a meaning looks like is a token edit there.
 * A state with no tint of its own (merged, idle) and the neutral tones sit on the cell surface;
 * `inactive` reads as muted on a chip.
 */
export const TONES: Record<Tone, ToneLook> = {
  start: {
    text: "text-state-start",
    chip: "bg-state-start-tint text-state-start",
  },
  question: {
    text: "text-state-question",
    chip: "bg-state-question-tint text-state-question",
  },
  review: {
    text: "text-state-review",
    chip: "bg-state-review-tint text-state-review",
  },
  qa: {
    text: "text-state-qa",
    chip: "bg-state-qa-tint text-state-qa",
  },
  permission: {
    text: "text-state-permission",
    chip: "bg-state-permission-tint text-state-permission",
  },
  plan: {
    text: "text-state-plan",
    chip: "bg-state-plan-tint text-state-plan",
  },
  // Ruling R20: a REPORT's state word is the user's to act on, in board 0.1's gold; its card stays cyan (board 5.6).
  report: {
    text: "text-state-report-cell",
    chip: "bg-state-report-cell-tint text-state-report-cell",
  },
  design: {
    text: "text-state-design",
    chip: "bg-state-design-tint text-state-design",
  },
  merge: {
    text: "text-state-merge",
    chip: "bg-state-merge-tint text-state-merge",
  },
  blocked: {
    text: "text-state-blocked",
    chip: "bg-state-blocked-tint text-state-blocked",
  },
  merged: {
    text: "text-state-merged",
    chip: "bg-surface-cell text-state-merged",
  },
  working: {
    text: "text-state-working",
    chip: "bg-state-working-tint text-state-working",
  },
  idle: {
    text: "text-state-idle",
    chip: "bg-surface-cell text-state-idle",
  },
  success: {
    text: "text-success",
    chip: "bg-surface-cell text-success",
  },
  danger: {
    text: "text-danger",
    chip: "bg-danger-tint text-danger",
  },
  progress: {
    text: "text-progress",
    chip: "bg-progress-tint text-progress",
  },
  attention: {
    text: "text-attention",
    chip: "bg-attention-tint text-attention",
  },
  inactive: {
    text: "text-inactive",
    chip: "bg-surface-cell text-fg-muted",
  },
};

/** One column of `TONES` as a recipe axis: each tone's complete string for that place. */
export function toneVariants(place: keyof ToneLook): Record<Tone, string> {
  return Object.fromEntries(Object.entries(TONES).map(([tone, look]) => [tone, look[place]])) as Record<Tone, string>;
}
