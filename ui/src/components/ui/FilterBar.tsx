import { useId, type ComponentProps } from "react";
import { FOCUS_RING } from "./focusRing";
import { Label } from "./Label";
import { PRESSED } from "./pressed";
import { useRadioKeys } from "./radioKeys";
import { recipe } from "./recipe";
import { SEGMENT } from "./segment";
import { NARROW_ONLY, WIDE_ONLY } from "./shown";

/** The caption at the left, then the options, which wrap; a phone shows no caption (board 5.1's phone). */
const bar = recipe({
  base: "flex flex-wrap items-center gap-x-2.5 gap-y-2",
  variants: {},
  defaults: {},
});

/** The options joined edge to edge (board `.seg`): each overlaps its neighbour's border by 1px. */
const group = recipe({
  base: "flex flex-wrap",
  variants: {},
  defaults: {},
});

/**
 * One option (board 5.1's `.seg span`): 12px mono capitals in a bordered box, joined to the next; the checked one
 * filled, raised over its neighbours so its whole border shows. A `done` option (D9) wears the success colour.
 * 44px tall on a phone.
 */
const option = recipe({
  base: `relative -mr-px cursor-pointer rounded-none border px-2.5 py-1.5 font-mono text-xs/[normal] tracking-wider uppercase max-wide:min-h-11 max-wide:min-w-11 ${FOCUS_RING} focus-visible:z-20`,
  variants: {
    state: {
      checked: SEGMENT.checked,
      unchecked: SEGMENT.unchecked,
      "done-checked": `z-10 border-success bg-success text-fg-on-fill ${PRESSED.filled}`,
      "done-unchecked": `border-success bg-transparent text-success ${PRESSED.success}`,
    },
  },
  defaults: { state: "unchecked" },
});

/**
 * An option: what it shows, its words, its few words on a phone (`short`, board 5.1's phone; none: its words), and its
 * tone (`done`: green, D9). Its name is always its whole words.
 */
export type FilterOption<V extends string> = { value: V; label: string; short?: string; tone: "live" | "done" };

export type FilterBarProps<V extends string> = Omit<ComponentProps<"div">, "className" | "style" | "role" | "children" | "onChange" | "ref"> & {
  /** The caption at the left that names the group ("Show"). */
  label: string;
  value: V;
  /** The options, in their order; they wrap. */
  options: readonly FilterOption<V>[];
  onValueChange(value: V): void;
};

/**
 * A one-line filter (board 5.1's batch chips): a caption, then a radio group of joined options (`role="radiogroup"`
 * named by the caption, each option a `radio`). The checked option is the one tab stop; the arrow keys move the check
 * and the focus (`useRadioKeys`). `Segmented` is the form's look: spaced options under a caption.
 */
export function FilterBar<V extends string>({ label, value, options, onValueChange, ...div }: FilterBarProps<V>) {
  const captionId = useId();
  const { groupRef, choose, onKeyDown } = useRadioKeys(options, value, onValueChange);
  return (
    <div className={bar()}>
      {/* Board 5.1's phone draws no caption: there it names the group for assistive technology only. */}
      <span className="max-wide:sr-only">
        <Label id={captionId}>{label}</Label>
      </span>
      <div ref={groupRef} role="radiogroup" aria-labelledby={captionId} {...div} className={group()}>
        {options.map((each, index) => {
          const isChecked = each.value === value;
          const state = each.tone === "done" ? (isChecked ? "done-checked" : "done-unchecked") : isChecked ? "checked" : "unchecked";
          return (
            <button
              key={each.value}
              type="button"
              role="radio"
              aria-checked={isChecked}
              aria-label={each.short === undefined || each.short === each.label ? undefined : each.label}
              tabIndex={isChecked ? 0 : -1}
              data-value={each.value}
              data-tone={each.tone}
              className={option({ state })}
              onClick={() => choose(each.value)}
              onKeyDown={(event) => onKeyDown(event, index)}
            >
              {each.short === undefined || each.short === each.label ? (
                each.label
              ) : (
                <>
                  <span className={WIDE_ONLY}>{each.label}</span>
                  <span className={NARROW_ONLY}>{each.short}</span>
                </>
              )}
            </button>
          );
        })}
      </div>
    </div>
  );
}
