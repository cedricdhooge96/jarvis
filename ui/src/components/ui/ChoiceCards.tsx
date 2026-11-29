import { useId, type ComponentProps } from "react";
import { FOCUS_RING } from "./focusRing";
import { Label } from "./Label";
import { PRESSED } from "./pressed";
import { useRadioKeys } from "./radioKeys";
import { recipe } from "./recipe";

/** Board 4.3's source cards: two abreast on every width, 8px apart. */
const grid = recipe({ base: "grid grid-cols-2 gap-2", variants: {}, defaults: {} });

/**
 * One card (board 4.3's `.pane.col`): its title over its words, 8px by 10px in; the checked one in the accent edge on
 * its tint (it keeps its edge under the pointer). 44px tall at least on a phone.
 */
const card = recipe({
  base: `flex min-w-0 cursor-pointer flex-col items-start gap-1 rounded-none border px-2.5 py-2 text-left font-body max-wide:min-h-11 ${PRESSED.tint} ${FOCUS_RING}`,
  variants: {
    state: {
      checked: "border-accent bg-accent-tint",
      unchecked: "border-edge bg-surface-panel hover:border-accent-dim",
    },
  },
  defaults: { state: "unchecked" },
});

/** Its title: the caption's mono capitals in the accent (`.lbl.cy`). */
const title = recipe({ base: "font-mono text-xs tracking-widest text-accent uppercase", variants: {}, defaults: {} });

/** Its words: 12px, muted. */
const detail = recipe({ base: "text-xs text-fg-muted", variants: {}, defaults: {} });

export type ChoiceCard<V extends string> = { value: V; title: string; detail: string };

export type ChoiceCardsProps<V extends string> = Omit<ComponentProps<"div">, "className" | "style" | "role" | "children" | "onChange" | "ref"> & {
  /** The caption over the cards that names the group ("Source"). */
  label: string;
  value: V;
  /** The cards, in their order, two to a row. */
  options: readonly ChoiceCard<V>[];
  onValueChange(value: V): void;
};

/**
 * A labelled radio group of cards (board 4.3's sources; it replaced the start screen's scope cards): each card a
 * `radio` named by its title and words, the checked one the one tab stop; the arrow keys move the check and the focus
 * (`useRadioKeys`, as `Segmented`'s).
 */
export function ChoiceCards<V extends string>({ label, value, options, onValueChange, ...div }: ChoiceCardsProps<V>) {
  const captionId = useId();
  const { groupRef, choose, onKeyDown } = useRadioKeys(options, value, onValueChange);
  return (
    <>
      <Label as="p" id={captionId}>
        {label}
      </Label>
      <div ref={groupRef} role="radiogroup" aria-labelledby={captionId} {...div} className={grid()}>
        {options.map((each, index) => {
          const isChecked = each.value === value;
          return (
            <button
              key={each.value}
              type="button"
              role="radio"
              aria-checked={isChecked}
              tabIndex={isChecked ? 0 : -1}
              data-value={each.value}
              className={card({ state: isChecked ? "checked" : "unchecked" })}
              onClick={() => choose(each.value)}
              onKeyDown={(event) => onKeyDown(event, index)}
            >
              <span className={title()}>{each.title}</span>
              <span className={detail()}>{each.detail}</span>
            </button>
          );
        })}
      </div>
    </>
  );
}
