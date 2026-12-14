import type { AskKind } from "../../model/ask";

/**
 * A Question's frame in its kind's colour (board 0.2 c, `flow.css` `.card.k-*`), one whole string per kind (Ruling
 * F2), shared by the two primitives that wear it: the open or closed card (`Card`, over its tint) and the closed
 * Question's row (`ListRow`, on the panel's ground, never the tint), so a row reads as the same kind of thing as its
 * card and the two cannot drift (the user, after 3c). Every kind is framed 1px all round; a permission prompt's
 * frame is dashed (board 5.10: no left rule).
 */
export const QUESTION_FRAME: Record<AskKind, string> = {
  start: "border-state-start",
  question: "border-state-question",
  review: "border-state-review",
  permission: "border-dashed border-state-permission",
  plan: "border-state-plan",
  report: "border-state-report",
  design: "border-state-design",
  qa: "border-state-qa",
  merge: "border-state-merge",
  setup: "border-state-setup",
};

/**
 * The rule inside a Question's card (a line above its foot or a detail section), one whole string per kind: the
 * Plan card's violet edge (board 5.2) and the design card's (board 5.7, `k-pl`), the merge card's green one, the panel's
 * edge on every other kind.
 */
export const QUESTION_RULE: Record<AskKind, string> = {
  start: "border-state-start-edge",
  question: "border-edge",
  review: "border-state-review-edge",
  permission: "border-edge",
  plan: "border-state-plan-edge",
  report: "border-edge",
  design: "border-state-design-edge",
  qa: "border-edge",
  merge: "border-state-merge-edge",
  setup: "border-edge",
};

/**
 * The glow of a Question that takes an answer, in its kind's colour (`flow.css` `.st-cb` and `.st-bbreathe`: a
 * box-shadow in `--card-glow`, 2.4 s, a permission's 1.2 s): an open card's (`Card`), and its kind's chip in a phone's
 * Needs you list (`NeedsYouList`, board 7.6). The wearer stops it with reduced motion.
 */
export const QUESTION_GLOW: Record<AskKind, string> = {
  start: "animate-card-glow [--card-glow:var(--color-state-start)]",
  question: "animate-card-glow [--card-glow:var(--color-state-question)]",
  review: "animate-card-glow [--card-glow:var(--color-state-review)]",
  permission: "animate-card-glow-fast [--card-glow:var(--color-state-permission)]",
  plan: "animate-card-glow [--card-glow:var(--color-state-plan)]",
  report: "animate-card-glow [--card-glow:var(--color-state-report)]",
  design: "animate-card-glow [--card-glow:var(--color-state-design)]",
  qa: "animate-card-glow [--card-glow:var(--color-state-qa)]",
  merge: "animate-card-glow [--card-glow:var(--color-state-merge)]",
  setup: "animate-card-glow [--card-glow:var(--color-state-setup)]",
};

/** The ink of a Question's head in its kind's colour: a card's label and time, a closed row's heading and mark. */
export const QUESTION_INK: Record<AskKind, string> = {
  start: "text-state-start",
  question: "text-state-question",
  review: "text-state-review",
  permission: "text-state-permission",
  plan: "text-state-plan",
  report: "text-state-report",
  design: "text-state-design",
  qa: "text-state-qa",
  merge: "text-state-merge",
  setup: "text-state-setup",
};
