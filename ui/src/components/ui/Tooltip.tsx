import { useId, useLayoutEffect, useRef, useState, type FocusEvent, type PointerEvent, type ReactNode } from "react";
import { recipe } from "./recipe";

/*
 * Ruling I-6: positioned by CSS from the trigger's box, with no positioning library. The tip is a
 * `popover="manual"` element, shown in the top layer, so no scroll area's `overflow`, no
 * transformed or contained ancestor and no modal dialog clips or covers it; its place is two custom
 * properties set from the trigger's `getBoundingClientRect()` once it shows, kept 8px inside the
 * window at both edges, under the trigger or, with no room there, over it. Without the popover API
 * it is the same `position: fixed` element shown by `hidden`, which an ancestor's `transform` could
 * still trap (no caller has one). Anchor positioning would need no script, but WebKitGTK may not
 * have it, and then the box read is needed anyway: one path, not two.
 */

/** The space between the trigger and its tip: the spacing scale's `1`. */
const TRIGGER_GAP_PX = 4;

/** The least space between the tip and the window's edge. */
const EDGE_PX = 8;

const tip = recipe({
  base: "pointer-events-none fixed inset-auto top-(--tip-y) left-(--tip-x) z-50 m-0 w-max max-w-xs border border-edge bg-surface-panel px-2 py-1 font-mono text-xs text-fg",
  variants: {},
  defaults: {},
});

/*
 * Whether the page's last input was a key: a focus shows a tip only then. `:focus-visible` alone is
 * not enough: a Dialog gives the focus back by script, and where a click does not focus a button
 * (macOS, iOS) a text field that held the focus makes that script focus visible after a mouse close.
 * One pair of listeners for the page, in the capture phase, so no handler that stops an event hides it.
 */
let lastInputWasKey = false;
if (typeof document !== "undefined") {
  document.addEventListener("keydown", () => (lastInputWasKey = true), true);
  document.addEventListener("pointerdown", () => (lastInputWasKey = false), true);
}

/** A control that takes no press: its tip goes, as it may fire neither blur nor pointerleave. */
const DISABLED = ":disabled, [aria-disabled=true]";

/** The trigger's handlers a tip listens to, merged with the caller's own. */
export type TooltipTriggerProps<E extends HTMLElement> = {
  "aria-describedby"?: string | undefined;
  onPointerEnter?: ((event: PointerEvent<E>) => void) | undefined;
  onPointerLeave?: ((event: PointerEvent<E>) => void) | undefined;
  onPointerDown?: ((event: PointerEvent<E>) => void) | undefined;
  onFocus?: ((event: FocusEvent<E>) => void) | undefined;
  onBlur?: ((event: FocusEvent<E>) => void) | undefined;
};

/** Whether the page's last input was a key: a focus that follows it shows a tip (or a help's words, `Help`). */
export function lastInputWasKeyboard(): boolean {
  return lastInputWasKey;
}

/**
 * Puts `shown` under `anchor` (or over it with no room below), centred on it and kept inside the window: a tip, and a
 * help's words (`Help`, issue #61), each through the two custom properties `--tip-x` and `--tip-y`.
 */
export function placeBeside(shown: HTMLElement, anchor: HTMLElement): void {
  const at = anchor.getBoundingClientRect();
  const size = shown.getBoundingClientRect();
  const width = document.documentElement.clientWidth;
  const height = document.documentElement.clientHeight;
  const centred = at.left + at.width / 2 - size.width / 2;
  const x = Math.max(EDGE_PX, Math.min(centred, width - EDGE_PX - size.width));
  const below = at.bottom + TRIGGER_GAP_PX;
  const y = below + size.height <= height - EDGE_PX ? below : Math.max(EDGE_PX, at.top - TRIGGER_GAP_PX - size.height);
  shown.style.setProperty("--tip-x", `${Math.round(x)}px`);
  shown.style.setProperty("--tip-y", `${Math.round(y)}px`);
}

/**
 * A tip for an icon-only control (spec item 11): `text`, the control's own name, shown under a
 * hovering mouse and on a focus that follows a key (`lastInputWasKey`), never on a tap, so a phone,
 * which has no hover, never opens it, and a tip is never the only home of a fact. It hides on leave
 * (unless a key's focus showed it), on blur, on a press, on scroll and when its control turns
 * disabled. `own["aria-label"]`, the trigger's name, unties a tip that says no more than it. Escape hides it and goes on to the page: a tip the user never opened is no
 * layer of its own, so inside a `Dialog` the same Escape closes the dialog, one press as before, also
 * when a closed dialog's focus came back to an icon button and showed its tip. The trigger takes `trigger` (its `aria-describedby` and handlers,
 * merged with `own`, the caller's), and `tooltip` goes beside it.
 */
export function useTooltip<E extends HTMLElement>(
  text: string,
  own: TooltipTriggerProps<E> & { "aria-label"?: string | undefined } = {},
): { trigger: TooltipTriggerProps<E>; tooltip: ReactNode } {
  const id = useId();
  const tipRef = useRef<HTMLSpanElement>(null);
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  // Shown by a keyboard focus: a pointer that leaves does not hide it.
  const byFocus = useRef(false);

  useLayoutEffect(() => {
    const shown = tipRef.current;
    if (!shown) {
      return;
    }
    const popover = supportsPopover();
    if (!anchor) {
      if (popover && shown.matches(":popover-open")) {
        shown.hidePopover();
      }
      return;
    }
    const hide = () => setAnchor(null);
    if (anchor.matches(DISABLED)) {
      hide();
      return;
    }
    if (popover && !shown.matches(":popover-open")) {
      shown.showPopover();
    }
    placeBeside(shown, anchor);
    // Escape hides it, wherever the focus is, and is left to the page (a Dialog's own Escape). A
    // held Escape's repeats are no new press: the tip a returned focus just showed stays.
    const escaped = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !event.isComposing && !event.repeat) {
        hide();
      }
    };
    // A control turned disabled under its tip (the gear with the engine down).
    const disabled = new MutationObserver(() => {
      if (anchor.matches(DISABLED)) {
        hide();
      }
    });
    disabled.observe(anchor, { attributes: true, attributeFilter: ["disabled", "aria-disabled"] });
    document.addEventListener("keydown", escaped, true);
    window.addEventListener("scroll", hide, { capture: true, passive: true });
    window.addEventListener("resize", hide);
    return () => {
      disabled.disconnect();
      document.removeEventListener("keydown", escaped, true);
      window.removeEventListener("scroll", hide, true);
      window.removeEventListener("resize", hide);
    };
    // The text is a dependency: a toggle's tip changes its words while it shows, and its width with them.
  }, [anchor, text]);

  // A tip that only says the trigger's name is not tied by `aria-describedby`: a screen reader
  // would say the name twice. The caller's own description passes through either way.
  const describedBy = [own["aria-describedby"], own["aria-label"] === text ? undefined : id].filter(Boolean).join(" ") || undefined;
  const trigger: TooltipTriggerProps<E> = {
    "aria-describedby": describedBy,
    onPointerEnter(event) {
      own.onPointerEnter?.(event);
      if (event.pointerType === "mouse") {
        setAnchor(event.currentTarget);
      }
    },
    onPointerLeave(event) {
      own.onPointerLeave?.(event);
      if (!byFocus.current) {
        setAnchor(null);
      }
    },
    onPointerDown(event) {
      own.onPointerDown?.(event);
      setAnchor(null);
    },
    onFocus(event) {
      own.onFocus?.(event);
      if (lastInputWasKey) {
        byFocus.current = true;
        setAnchor(event.currentTarget);
      }
    },
    onBlur(event) {
      own.onBlur?.(event);
      byFocus.current = false;
      setAnchor(null);
    },
  };
  // Always in the page, so `aria-describedby` names it shut or shown; the popover API hides it while
  // it is not open, and without the API `hidden` does.
  const popover = supportsPopover();
  const tooltip = (
    <span ref={tipRef} id={id} role="tooltip" popover={popover ? "manual" : undefined} hidden={anchor === null && !popover} className={tip()} data-part="tooltip">
      {text}
    </span>
  );
  return { trigger, tooltip };
}

/** Whether the browser has the popover API (the top layer); else the tip is a plain fixed element. Read each time: a test takes it away. */
export function supportsPopover(): boolean {
  return typeof HTMLElement !== "undefined" && typeof HTMLElement.prototype.showPopover === "function";
}
