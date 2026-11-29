import { useId, useRef, type KeyboardEvent } from "react";
import { FOCUS_RING } from "./focusRing";
import { PRESSED } from "./pressed";
import { recipe } from "./recipe";

/** The chips' row: they wrap on a narrow card. */
const row = recipe({ base: "flex flex-wrap gap-1.5", variants: {}, defaults: {} });

/**
 * One answer as a chip (board 5.2's `.chip`): mono capitals in a box, the picked one in the plan's violet on its fill.
 * 44px tall on a phone, as any touch target.
 */
const chip = recipe({
  base: `min-h-7 cursor-pointer rounded-none border px-2 py-0.5 font-mono text-xs tracking-wider uppercase disabled:cursor-default max-wide:min-h-11 max-wide:text-sm/[normal] ${PRESSED.tint} ${FOCUS_RING}`,
  variants: {
    state: {
      picked: "border-state-plan bg-state-plan-chip text-state-plan",
      unpicked: "border-edge bg-transparent text-fg-muted hover:not-disabled:border-accent-dim hover:not-disabled:text-fg",
    },
  },
  defaults: { state: "unpicked" },
});

export type PickChipsOption = {
  /** The answer. */
  text: string;
  /** What to say beside it ("default"): part of its name. */
  tag?: string;
};

export type PickChipsProps = {
  /** The open point the chips answer: shown over them, and the group's name. */
  label: string;
  /** The answers, in their order, two to six. */
  options: readonly PickChipsOption[];
  /** The index of the picked one. */
  value: number;
  onValueChange(value: number): void;
  /** The picks are shown and cannot change (a closed card, a reply on its way). */
  disabled?: boolean;
};

const STEPS: Partial<Record<string, 1 | -1>> = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 };

/**
 * A "You decide" point (board 5.2, Decision D5): its question and one chip for each answer, a radio group. The picked
 * chip is the one tab stop and carries a tick; the arrow keys move the pick and the focus, wrapping at the ends. A
 * pick changes nothing until the card is answered.
 */
export function PickChips({ label, options, value, onValueChange, disabled = false }: PickChipsProps) {
  const labelId = useId();
  const groupRef = useRef<HTMLDivElement>(null);

  function onKeyDown(event: KeyboardEvent<HTMLButtonElement>, index: number) {
    const step = STEPS[event.key];
    if (step === undefined) {
      return;
    }
    event.preventDefault();
    const to = (index + step + options.length) % options.length;
    groupRef.current?.querySelectorAll<HTMLButtonElement>("[role=radio]")[to]?.focus();
    onValueChange(to);
  }

  return (
    <div className="flex flex-col gap-1.5">
      <span id={labelId}>{label}</span>
      <div ref={groupRef} role="radiogroup" aria-labelledby={labelId} className={row()}>
        {options.map((option, index) => {
          const isPicked = index === value;
          return (
            <button
              // An answer is its place: two answers may read the same.
              key={index}
              type="button"
              role="radio"
              aria-checked={isPicked}
              tabIndex={isPicked ? 0 : -1}
              disabled={disabled}
              className={chip({ state: isPicked ? "picked" : "unpicked" })}
              onClick={() => onValueChange(index)}
              onKeyDown={(event) => onKeyDown(event, index)}
            >
              {option.tag ? `${option.text} · ${option.tag}` : option.text}
              {isPicked ? <span aria-hidden="true"> ✓</span> : null}
            </button>
          );
        })}
      </div>
    </div>
  );
}
