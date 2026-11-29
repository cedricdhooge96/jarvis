import { useEffect, type RefObject } from "react";

/**
 * Keeps the keyboard focus in a region across re-renders: when the focused control inside `ref` goes or turns disabled (a pressed Retry, now
 * queued), the focus moves to the region's `[data-focus-home]` instead of dropping to the body.
 * A control that stays keeps the focus by itself, as React keeps its node.
 */
export function useFocusHome(ref: RefObject<HTMLElement | null>): void {
  useEffect(() => {
    const region = ref.current;
    if (region === null) {
      return;
    }
    let focused: HTMLElement | null = null;
    const onFocusIn = (event: FocusEvent) => {
      focused = event.target instanceof HTMLElement ? event.target : null;
    };
    const isLost = (element: HTMLElement) => !element.isConnected || (element as HTMLElement & { disabled?: boolean }).disabled === true;
    // Focus the viewer moved away (to a control outside the region, or a click on blank space,
    // which leaves the control as it was) is the viewer's: forget it. A control that left the
    // focus because it went or turned off is the rescue's.
    const onFocusOut = (event: FocusEvent) => {
      const left = event.target;
      if (event.relatedTarget instanceof Node) {
        if (!region.contains(event.relatedTarget)) {
          focused = null;
        }
        return;
      }
      queueMicrotask(() => {
        if (focused === left && left instanceof HTMLElement && !isLost(left)) {
          focused = null;
        }
      });
    };
    const rescue = () => {
      if (focused === null || !isLost(focused)) {
        return;
      }
      const active = document.activeElement;
      const wasDropped = active === null || active === document.body || active === focused;
      focused = null;
      if (wasDropped) {
        const home = region.matches("[data-focus-home]") ? region : region.querySelector<HTMLElement>("[data-focus-home]");
        home?.focus();
      }
    };
    const observer = new MutationObserver(rescue);
    observer.observe(region, { subtree: true, childList: true, attributes: true, attributeFilter: ["disabled"] });
    region.addEventListener("focusin", onFocusIn);
    region.addEventListener("focusout", onFocusOut);
    return () => {
      observer.disconnect();
      region.removeEventListener("focusin", onFocusIn);
      region.removeEventListener("focusout", onFocusOut);
    };
  }, [ref]);
}
