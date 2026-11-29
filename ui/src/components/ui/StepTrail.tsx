import { Fragment } from "react";
import { recipe } from "./recipe";

const list = recipe({
  base: "m-0 flex list-none flex-wrap items-center gap-x-2.5 gap-y-1 p-0",
  variants: {},
  defaults: {},
});

/** A step's words: mono capitals; the current one in the accent and underlined (board 3.1's header), the others muted. */
const step = recipe({
  base: "font-mono text-xs tracking-widest uppercase max-wide:text-sm/[inherit]",
  variants: {
    at: {
      current: "border-b-2 border-accent pb-0.5 text-accent",
      other: "text-fg-muted",
    },
  },
  defaults: { at: "other" },
});
const dot = recipe({
  base: "font-mono text-xs text-fg-muted",
  variants: {},
  defaults: {},
});

export type StepTrailProps<Id extends string> = {
  /** What the steps are, which names the list. */
  label: string;
  steps: readonly { id: Id; label: string }[];
  current: Id;
};

/**
 * Where a set of screens is (board 3.1's `1 Machines · 2 Repositories`): each step's words, a dot between, the
 * current step in the accent, underlined and `aria-current="step"`. Words only: no step is a control.
 */
export function StepTrail<Id extends string>({ label, steps, current }: StepTrailProps<Id>) {
  return (
    <ol aria-label={label} className={list()}>
      {steps.map(({ id, label: words }, index) => (
        <Fragment key={id}>
          {index > 0 ? (
            <li aria-hidden="true" className={dot()}>
              ·
            </li>
          ) : null}
          <li className={step({ at: id === current ? "current" : "other" })} aria-current={id === current ? "step" : undefined} data-step={id}>
            {words}
          </li>
        </Fragment>
      ))}
    </ol>
  );
}
