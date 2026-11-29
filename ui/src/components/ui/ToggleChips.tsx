import { useId } from "react";
import { FOCUS_RING } from "./focusRing";
import { PRESSED } from "./pressed";
import { recipe } from "./recipe";

/** The chips' row: they wrap on a narrow dialog. */
const row = recipe({ base: "flex flex-wrap gap-1.5", variants: {}, defaults: {} });

/**
 * One value as a chip (board P2-D's `Critical ✓`, `Minor`): mono capitals in a box, an on chip in the success colour
 * (gold while its change waits for Apply), an off chip muted. 44px tall on a phone, as any touch target.
 */
const chip = recipe({
  base: `min-h-7 cursor-pointer rounded-none border bg-transparent px-2 py-0.5 font-mono text-xs tracking-wider uppercase disabled:cursor-default max-wide:min-h-11 max-wide:text-sm/[normal] ${PRESSED.tint} ${FOCUS_RING}`,
  variants: {
    state: {
      on: "border-success text-success",
      staged: "border-attention text-attention",
      off: "border-edge text-fg-muted hover:not-disabled:border-accent-dim hover:not-disabled:text-fg",
    },
  },
  defaults: { state: "off" },
});

export type ToggleChipsOption = { value: string; label: string };

export type ToggleChipsProps = {
  /** What the chips are for ("Blocks on"): shown beside them, the group's name. */
  label: string;
  /** The values, in their order. */
  options: readonly ToggleChipsOption[];
  /** The values that are on. */
  values: readonly string[];
  /** `live` (default); `staged`: the on chips wait for Apply and wear gold (Settings). */
  tone?: "live" | "staged";
  /** A press: the value and whether it is on now. */
  onToggle(value: string, on: boolean): void;
  /** The values are shown and cannot change (a remote tab). */
  disabled?: boolean;
};

/**
 * A few values that are each on or off (the severities a review blocks on): a labelled `group` of `button`s with
 * `aria-pressed`, an on chip ticked. Each chip is its own tab stop. It changes nothing until Apply.
 */
export function ToggleChips({ label, options, values, tone = "live", onToggle, disabled = false }: ToggleChipsProps) {
  const labelId = useId();
  return (
    <div role="group" aria-labelledby={labelId} className="flex flex-wrap items-center gap-2">
      <span id={labelId} className="font-mono text-xs tracking-widest text-fg-muted uppercase">
        {label}
      </span>
      <div className={row()}>
        {options.map((option) => {
          const isOn = values.includes(option.value);
          return (
            <button
              key={option.value}
              type="button"
              aria-pressed={isOn}
              aria-label={option.label}
              disabled={disabled}
              className={chip({ state: isOn ? (tone === "staged" ? "staged" : "on") : "off" })}
              onClick={() => onToggle(option.value, !isOn)}
            >
              {option.label}
              {isOn ? <span aria-hidden="true"> ✓</span> : null}
            </button>
          );
        })}
      </div>
    </div>
  );
}
