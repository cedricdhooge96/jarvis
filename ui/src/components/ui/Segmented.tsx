import { useId, type ComponentProps } from "react";
import { Label } from "./Label";
import { recipe } from "./recipe";
import { FOCUS_RING } from "./focusRing";
import { PRESSED } from "./pressed";
import { SEGMENT } from "./segment";
import { useRadioKeys } from "./radioKeys";

/** The options' row: they wrap on a narrow dialog; `joined` options touch, as one control (board 4.1). */
const group = recipe({
  base: "flex flex-wrap",
  variants: { look: { spaced: "gap-2", joined: "" } },
  defaults: { look: "spaced" },
});

/** One option: a 44px bordered toggle, the checked one in the accent on its tint. */
const option = recipe({
  // The fill is each state's: a `bg-transparent` in the base would sort over the checked tint.
  base: `min-h-11 cursor-pointer rounded-none border px-3 font-body text-sm/[normal] ${FOCUS_RING}`,
  variants: {
    state: {
      checked: `border-accent bg-accent-tint text-accent ${PRESSED.accent}`,
      // Who decides (board 3.6's chips, board 0.1: colour says who acts): Ask me checked in gold, Automatic neutral.
      "checked-you": `border-attention bg-attention-tint text-attention ${PRESSED.accent}`,
      "checked-auto": `border-fg-muted bg-surface-field text-fg ${PRESSED.accent}`,
      // Checked while staged, not applied yet: gold.
      staged: `border-attention bg-attention-tint text-attention ${PRESSED.accent}`,
      unchecked: `border-edge bg-transparent text-fg-muted hover:not-disabled:border-accent-dim hover:not-disabled:text-fg disabled:cursor-not-allowed disabled:opacity-50 ${PRESSED.accent}`,
      // Board 4.1's switch: the checked segment filled, each over its neighbour's border by 1px.
      "joined-checked": `relative -mr-px ${SEGMENT.checked} focus-visible:z-20`,
      "joined-unchecked": `relative -mr-px ${SEGMENT.unchecked} focus-visible:z-20`,
    },
  },
  defaults: { state: "unchecked" },
});

export type SegmentedOption<V extends string> = {
  value: V;
  label: string;
  /** It cannot be chosen here; the caller says why in words beside the group (a struck word alone is not enough). */
  disabled?: boolean;
  /** Who acts when it is checked (board 0.1): `you` gold, `auto` neutral; none: the accent. */
  who?: "you" | "auto";
};

export type SegmentedProps<V extends string> = Omit<ComponentProps<"div">, "className" | "style" | "role" | "children" | "onChange" | "ref"> & {
  /** The caption that names the group. */
  label: string;
  /** `caption` shows the label over the options; `hidden` keeps it for assistive technology only (a Settings row names it). */
  labelLook?: "caption" | "hidden";
  /**
   * `spaced` (default): the options apart, the checked one on the accent's tint, gold while `staged` (Settings). `joined`
   * (board 4.1's after-rating switch, the batch menu's New Items): one control, the checked segment filled with a ✓; it
   * acts at once, so it takes no `tone`.
   */
  look?: "spaced" | "joined";
  /** `live` (default); `staged`: the checked option waits for Apply, so it wears gold (Settings). */
  tone?: "live" | "staged";
  value: V;
  /** A few options (two to six: a ladder's steps), in their order; they wrap. */
  options: readonly SegmentedOption<V>[];
  onValueChange(value: V): void;
};

/**
 * A labelled radio group of a few options (`role="radiogroup"`, each option a `radio`): the checked
 * option is the one tab stop, and the arrow keys move the check and the focus to the next or the
 * previous option, wrapping at the ends. A press on the checked option changes nothing.
 */
export function Segmented<V extends string>({ label, labelLook = "caption", look = "spaced", tone = "live", value, options, onValueChange, ...div }: SegmentedProps<V>) {
  const captionId = useId();
  const { groupRef, choose, onKeyDown } = useRadioKeys(options, value, onValueChange);

  return (
    <div className="grid gap-2">
      {labelLook === "caption" ? (
        <Label id={captionId}>{label}</Label>
      ) : (
        <span id={captionId} className="sr-only">
          {label}
        </span>
      )}
      <div ref={groupRef} role="radiogroup" aria-labelledby={captionId} {...div} className={group({ look })}>
        {options.map((each, index) => {
          const isChecked = each.value === value;
          const checked = each.who === undefined ? "checked" : each.who === "you" ? "checked-you" : "checked-auto";
          const state = look === "joined" ? (isChecked ? "joined-checked" : "joined-unchecked") : isChecked ? (tone === "staged" ? "staged" : checked) : "unchecked";
          return (
            <button
              key={each.value}
              type="button"
              role="radio"
              aria-checked={isChecked}
              tabIndex={isChecked ? 0 : -1}
              disabled={each.disabled === true}
              className={option({ state })}
              onClick={() => choose(each.value)}
              onKeyDown={(event) => onKeyDown(event, index)}
            >
              {/* The ✓ says which is chosen beyond the fill or the tint (never colour alone; Ruling R42 for the spaced
                  look of Settings, before the words); the option's name is its words. */}
              {look === "spaced" && isChecked ? <span aria-hidden="true">{"✓ "}</span> : null}
              {each.label}
              {look === "joined" && isChecked ? <span aria-hidden="true">{" ✓"}</span> : null}
            </button>
          );
        })}
      </div>
    </div>
  );
}
