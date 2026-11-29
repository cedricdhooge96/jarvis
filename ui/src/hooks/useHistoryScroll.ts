import { useEffect, useLayoutEffect, useRef, type RefObject } from "react";
import type { HistoryLine } from "../model/messages";

/**
 * Shows the newest history line: the list scrolls to its end when
 * its lines change, and only then, so a viewer who scrolled back keeps their place across other
 * renders. A list that was folded away scrolls to its end once it opens and has a size again. It
 * follows the list rendered now: a history box that gains its list later (one that held only the
 * composer) is watched from then on.
 */
export function useHistoryScroll(ref: RefObject<HTMLElement | null>, lines: readonly HistoryLine[]): void {
  const key = JSON.stringify(lines);
  useLayoutEffect(() => {
    const list = ref.current;
    if (list !== null) {
      list.scrollTop = list.scrollHeight;
    }
  }, [ref, key]);

  const watched = useRef<{ list: HTMLElement; observer: ResizeObserver } | null>(null);
  // After every render: a comparison, unless the rendered list is another one than the watched.
  useEffect(() => {
    const list = ref.current;
    if (watched.current?.list === list) {
      return;
    }
    watched.current?.observer.disconnect();
    watched.current = null;
    if (list === null) {
      return;
    }
    let height = list.clientHeight;
    const observer = new ResizeObserver(() => {
      const opened = height === 0 && list.clientHeight > 0;
      height = list.clientHeight;
      if (opened) {
        list.scrollTop = list.scrollHeight;
      }
    });
    observer.observe(list);
    watched.current = { list, observer };
  });
  useEffect(
    () => () => {
      watched.current?.observer.disconnect();
      watched.current = null;
    },
    [],
  );
}
