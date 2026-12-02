import { useEffect, useId, useLayoutEffect, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";
import { FOCUS_RING } from "./focusRing";
import { PRESSED_IN_GROUP } from "./pressed";
import { recipe } from "./recipe";
import { lastInputWasKeyboard, placeBeside, supportsPopover } from "./Tooltip";

/** The line a help's ? ends (a row's label, a section's lead): its words, then the ?, centred on the line. */
export const HELP_LINE = "flex min-w-0 items-center gap-1";

/** How long a hovering mouse rests on the ? before its words show, and how long they stay once it leaves (its bridge onto them). */
export const HELP_HOVER_MS = 150;

/**
 * The ? (issue #6): a 44px hit area around a 24px bordered box, kept inside its line (no bleed past the line's end: it
 * follows words that wrap on a phone, so it can end its section's line); the box in the accent and tinted while its
 * words show. The focus ring, the hover and the pressed look are the box's.
 */
const button = recipe({
  base: "group/fold -my-2.5 ml-0 grid size-11 flex-none cursor-pointer place-items-center border-0 bg-transparent p-0 text-accent focus-visible:outline-none",
  variants: {},
  defaults: {},
});
const box = recipe({
  base: `grid size-6 place-items-center border border-edge font-mono text-base leading-none group-hover/fold:border-accent-hover group-hover/fold:text-accent-hover ${PRESSED_IN_GROUP.fold} group-focus-visible/fold:outline-2 group-focus-visible/fold:outline-offset-2 group-focus-visible/fold:outline-focus group-aria-expanded/fold:border-accent group-aria-expanded/fold:bg-accent-tint group-aria-expanded/fold:text-accent`,
  variants: {},
  defaults: {},
});

/**
 * The words, over the page in the top layer (`popover="manual"`), so nothing under them moves, placed by `placeBeside`:
 * under the ?, over it with no room under, shifted to stay 8px inside the window. 36rem wide at most (the window less
 * 16px on a phone), wrapping; past 24rem tall (or the window less 16px) they scroll inside. A `span` (a fixed box is
 * a block), so they may sit in a label's line or a paragraph; their text can be selected.
 */
const words = recipe({
  base: `fixed inset-auto top-(--tip-y) left-(--tip-x) z-50 m-0 max-h-[min(24rem,calc(100dvh-16px))] w-max max-w-[min(36rem,calc(100vw-16px))] overflow-y-auto border border-accent bg-surface-panel px-3 py-2 text-left font-body text-sm font-normal tracking-normal text-fg normal-case select-text ${FOCUS_RING}`,
  variants: {},
  defaults: {},
});

/** Every reason the words show ends, and a hover that waits with them. */
function closeWords(timer: { current: number | undefined }, reasons: readonly ((shown: boolean) => void)[]): void {
  window.clearTimeout(timer.current);
  for (const set of reasons) {
    set(false);
  }
}

export type HelpProps = {
  /** What it explains: the ?'s name is "Help: <about>" ("Help: Parts"). */
  about: string;
  /** The words: a string, or phrasing content of a few lines (`OptionRow.Why`'s reason over its evidence). None: no ?. */
  words: ReactNode;
};

/**
 * Help (issues #6 and #61): a ? named "Help: <about>" whose words show at once in a popover anchored to it, over the
 * page, never in it, so nothing moves. A hovering mouse shows them after `HELP_HOVER_MS`; they stay while the pointer
 * travels onto them and rests there (their bridge), so their text can be selected, and go `HELP_HOVER_MS` after it
 * leaves both. A focus that follows a key shows them at once. A press (a click, a tap on a phone, which has no hover;
 * Enter or Space) keeps them open, and a second press closes them. Escape closes them (and only them: a Dialog under
 * them stays), as do a press outside the ? and its words and the focus leaving the ?. The words are always in the
 * page, tied to the ? by `aria-describedby`, so a screen reader reads them with its name; `aria-expanded` says whether
 * they show. With no words, nothing renders.
 */
export function Help({ about, words: text }: HelpProps) {
  if (text === undefined || text === null || text === "" || typeof text === "boolean") {
    return null;
  }
  return <HelpShown about={about} words={text} />;
}

function HelpShown({ about, words: text }: { about: string; words: ReactNode }) {
  const id = useId();
  const buttonRef = useRef<HTMLButtonElement>(null);
  const wordsRef = useRef<HTMLSpanElement>(null);
  // Why the words show: a hovering mouse, a focus that followed a key, a press that keeps them.
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const [kept, setKept] = useState(false);
  const shown = hovered || focused || kept;
  const timer = useRef<number | undefined>(undefined);

  function hoverAfterRest(next: boolean) {
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setHovered(next), HELP_HOVER_MS);
  }
  function close() {
    closeWords(timer, [setHovered, setFocused, setKept]);
  }

  useEffect(() => () => window.clearTimeout(timer.current), []);

  useLayoutEffect(() => {
    const shownWords = wordsRef.current;
    const anchor = buttonRef.current;
    if (!shownWords || !anchor) {
      return;
    }
    const popover = supportsPopover();
    if (!shown) {
      if (popover && shownWords.matches(":popover-open")) {
        shownWords.hidePopover();
      }
      return;
    }
    if (popover && !shownWords.matches(":popover-open")) {
      shownWords.showPopover();
    }
    const place = () => placeBeside(shownWords, anchor);
    place();
    // Escape closes the words, and only them: its default prevented, a Dialog under them leaves it be (`Dialog`'s Escape).
    const escaped = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !event.isComposing) {
        event.preventDefault();
        closeWords(timer, [setHovered, setFocused, setKept]);
      }
    };
    // A press outside the ? and its words closes them.
    const outside = (event: PointerEvent) => {
      const target = event.target;
      if (!(target instanceof Node) || (!anchor.contains(target) && !shownWords.contains(target))) {
        closeWords(timer, [setHovered, setFocused, setKept]);
      }
    };
    // They follow the ? as the page scrolls or the window changes; their own scroll moves nothing.
    const moved = (event: Event) => {
      if (!(event.target instanceof Node && shownWords.contains(event.target))) {
        place();
      }
    };
    document.addEventListener("keydown", escaped, true);
    document.addEventListener("pointerdown", outside, true);
    window.addEventListener("scroll", moved, { capture: true, passive: true });
    window.addEventListener("resize", place);
    return () => {
      document.removeEventListener("keydown", escaped, true);
      document.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("scroll", moved, true);
      window.removeEventListener("resize", place);
    };
    // The words are a dependency: new words while they show take a new size, so a new place.
  }, [shown, text]);

  // Only a mouse hovers: a pen or a finger presses, which keeps the words (a phone has no hover).
  const enter = (event: ReactPointerEvent) => {
    if (event.pointerType === "mouse") {
      hoverAfterRest(true);
    }
  };
  const leave = (event: ReactPointerEvent) => {
    if (event.pointerType === "mouse") {
      hoverAfterRest(false);
    }
  };
  const popover = supportsPopover();
  return (
    <>
      <button
        ref={buttonRef}
        type="button"
        aria-label={`Help: ${about}`}
        aria-describedby={id}
        aria-expanded={shown}
        data-action="toggle-help"
        className={button()}
        onPointerEnter={enter}
        onPointerLeave={leave}
        onFocus={() => setFocused(lastInputWasKeyboard())}
        onBlur={(event) => {
          // The focus going onto the words (a press to select their text) keeps them; anywhere else, they go.
          if (!(event.relatedTarget instanceof Node && wordsRef.current?.contains(event.relatedTarget))) {
            close();
          }
        }}
        onClick={() => {
          if (kept) {
            close();
          } else {
            window.clearTimeout(timer.current);
            setKept(true);
          }
        }}
      >
        <span className={box()} aria-hidden="true">
          ?
        </span>
      </button>
      <span
        ref={wordsRef}
        id={id}
        role="tooltip"
        // A press on them takes the focus (no ring: a pointer's), so selecting their text keeps them open.
        tabIndex={-1}
        popover={popover ? "manual" : undefined}
        hidden={!shown && !popover}
        data-part="help"
        className={words()}
        onPointerEnter={enter}
        onPointerLeave={leave}
        onBlur={(event) => {
          if (!(event.relatedTarget instanceof Node && (buttonRef.current?.contains(event.relatedTarget) || event.currentTarget.contains(event.relatedTarget)))) {
            close();
          }
        }}
      >
        {text}
      </span>
    </>
  );
}
