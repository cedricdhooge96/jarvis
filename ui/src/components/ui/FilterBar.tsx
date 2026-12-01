import { Fragment, useId, type ComponentProps, type ReactNode } from "react";
import { FOCUS_RING } from "./focusRing";
import { Label } from "./Label";
import { PRESSED } from "./pressed";
import { useRadioKeys } from "./radioKeys";
import { recipe } from "./recipe";
import { SEGMENT } from "./segment";
import { NARROW_ONLY, WIDE_ONLY } from "./shown";
import { useTooltip } from "./Tooltip";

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
 * An option's action (issue #35: a batch chip's cog): a square joined to its option, the option's tone, its icon centred,
 * 44px square on a phone. While what it opens is open (`aria-expanded`) its border and icon wear the accent (a done one
 * stays green, its fill none: only the checked option is filled). It is no radio: Tab reaches it, the arrow keys pass it.
 */
const action = recipe({
  base: `relative -mr-px grid min-w-8 cursor-pointer place-items-center rounded-none border bg-transparent px-1.5 max-wide:min-h-11 max-wide:min-w-11 ${FOCUS_RING} focus-visible:z-20`,
  variants: {
    tone: {
      live: `border-edge text-fg-muted hover:border-accent-dim hover:text-fg aria-expanded:z-10 aria-expanded:border-accent aria-expanded:text-accent ${PRESSED.accent}`,
      done: `border-success text-success aria-expanded:z-10 ${PRESSED.success}`,
    },
  },
  defaults: { tone: "live" },
});

/**
 * What an option's action does (issue #35: the cog on a batch's chip opens its menu): its name (`label`, required, as an
 * icon says nothing to a screen reader; "Settings of epic #40"), its icon, whether what it opens is open, and the id of
 * that part (`controls`).
 */
export type FilterAction = { label: string; icon: ReactNode; expanded: boolean; controls?: string; onPress(): void };

/**
 * An option: what it shows, its words, its few words on a phone (`short`, board 5.1's phone; none: its words), its
 * tone (`done`: green, D9) and, if it has one, its action (`FilterAction`), drawn joined after it. Its name is always its
 * whole words.
 */
export type FilterOption<V extends string> = { value: V; label: string; short?: string; tone: "live" | "done"; action?: FilterAction };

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
 * and the focus (`useRadioKeys`). An option's action (issue #35) is a plain button joined after it, its own tab stop.
 * `Segmented` is the form's look: spaced options under a caption.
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
            <Fragment key={each.value}>
              <button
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
              {each.action === undefined ? null : <OptionAction action={each.action} value={each.value} tone={each.tone} />}
            </Fragment>
          );
        })}
      </div>
    </div>
  );
}

/** An option's action: a button named by its label, which its tooltip shows under a hovering mouse and on keyboard focus. */
function OptionAction({ action: what, value, tone }: { action: FilterAction; value: string; tone: "live" | "done" }) {
  const { trigger, tooltip } = useTooltip<HTMLButtonElement>(what.label);
  return (
    <>
      <button
        type="button"
        aria-label={what.label}
        aria-expanded={what.expanded}
        aria-controls={what.controls}
        data-action="option-action"
        data-value={value}
        {...trigger}
        className={action({ tone })}
        onClick={what.onPress}
      >
        {what.icon}
      </button>
      {tooltip}
    </>
  );
}
