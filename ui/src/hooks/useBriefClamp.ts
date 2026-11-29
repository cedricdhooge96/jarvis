import { useLayoutEffect, useState, type RefObject } from "react";

/**
 * Whether the three-line clamp cuts the brief's text: only a cut
 * text needs More. It measures before the first paint, again when the box resizes (a narrower
 * column wraps more lines) and once the web fonts have loaded, as they change the wrapping.
 *
 * It measures only while the text is clamped (`isOpen` false): an open text is never cut, and
 * reading that would hide Less's own button the moment it folds the text, dropping its focus.
 */
export function useBriefClamp(ref: RefObject<HTMLElement | null>, text: string, isOpen: boolean): boolean {
  const [isCut, setCut] = useState(false);
  useLayoutEffect(() => {
    const element = ref.current;
    if (element === null || isOpen) {
      return;
    }
    const measure = () => setCut(element.scrollHeight > element.clientHeight);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    let isLive = true;
    void document.fonts.ready.then(() => {
      if (isLive) {
        measure();
      }
    });
    return () => {
      isLive = false;
      observer.disconnect();
    };
  }, [ref, text, isOpen]);
  return isCut;
}
