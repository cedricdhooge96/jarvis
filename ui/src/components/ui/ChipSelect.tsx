import type { ComponentProps } from "react";
import { FOCUS_RING } from "./focusRing";
import { PRESSED } from "./pressed";
import { recipe } from "./recipe";

/**
 * A chip the user can change (board 4.4's model and machine chips, D14; the flow chip of boards 4.1 and 4.4, user-flow
 * P4): a native `select` in the plain chip's box and the cyan `▾` that says it can change. `muted` (the model and the
 * machine): muted mono words (`.chip.n`); `accent` (the flow): its words cyan on the dim edge, as board 4.4 draws FEATURE ▾.
 * At its line's height on a desktop; 44px tall and 16px on a phone (a touch target, and no zoom).
 */
const chip = recipe({
  base: `min-w-0 max-w-full cursor-pointer appearance-none rounded-none border bg-surface-field py-0.75 pr-6 pl-2 font-mono text-xs ${PRESSED.tint} ${FOCUS_RING} disabled:cursor-not-allowed max-wide:min-h-11 max-wide:text-base`,
  variants: { tone: { muted: "border-edge text-fg-muted", accent: "border-edge text-accent" } },
  defaults: { tone: "muted" },
});

export type ChipSelectOption<V extends string> = { value: V; label: string };

export type ChipSelectProps<V extends string> = Omit<ComponentProps<"select">, "className" | "style" | "value" | "onChange" | "children" | "multiple" | "aria-label"> & {
  /** Its name for assistive technology: what the chip picks ("Model for #102"). */
  "aria-label": string;
  value: V;
  /** The values to pick from, in their order. */
  options: readonly ChipSelectOption<V>[];
  onValueChange(value: V): void;
  /** `muted` (default): a model or a machine; `accent`: the flow chip. */
  tone?: "muted" | "accent";
};

/** One value out of a few, in a chip's box: a row's model or machine on a start card. */
export function ChipSelect<V extends string>({ value, options, onValueChange, tone = "muted", ...rest }: ChipSelectProps<V>) {
  return (
    <span className="relative inline-flex min-w-0 max-w-full">
      <select
        {...rest}
        value={value}
        className={chip({ tone })}
        onChange={(event) => {
          const picked = options.find((each) => each.value === event.target.value);
          if (picked) {
            onValueChange(picked.value);
          }
        }}
      >
        {options.map((each) => (
          <option key={each.value} value={each.value}>
            {each.label}
          </option>
        ))}
      </select>
      <span aria-hidden="true" className="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2 text-xs text-accent">
        ▾
      </span>
    </span>
  );
}
