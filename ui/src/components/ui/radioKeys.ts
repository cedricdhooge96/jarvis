import { useRef, type KeyboardEvent } from "react";

const STEPS: Partial<Record<string, 1 | -1>> = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 };

/**
 * A radio group's keys (`Segmented`, `FilterBar`): the arrow keys move the check and the focus to the next or the
 * previous option, wrapping at the ends and passing a disabled one by; a press on the checked option changes nothing. The group's element takes
 * `groupRef`; each option's `onKeyDown` calls `onKeyDown(event, index)` and its `onClick` calls `choose(value)`.
 */
export function useRadioKeys<V extends string>(options: readonly { value: V; disabled?: boolean }[], value: V, onValueChange: (value: V) => void) {
  const groupRef = useRef<HTMLDivElement>(null);

  function choose(next: V) {
    if (next !== value) {
      onValueChange(next);
    }
  }

  function onKeyDown(event: KeyboardEvent<HTMLButtonElement>, index: number) {
    const step = STEPS[event.key];
    if (step === undefined) {
      return;
    }
    event.preventDefault();
    // A disabled option is passed by, as a browser's own radio group does.
    let to = index;
    for (let moved = 0; moved < options.length; moved += 1) {
      to = (to + step + options.length) % options.length;
      if (options[to]?.disabled !== true) {
        break;
      }
    }
    groupRef.current?.querySelectorAll<HTMLButtonElement>("[role=radio]")[to]?.focus();
    choose(options[to]!.value);
  }

  return { groupRef, choose, onKeyDown };
}
