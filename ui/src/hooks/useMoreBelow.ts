import { useLayoutEffect, useState, type RefObject } from "react";
import { fadeFollowsScroll, moreBelow } from "../model/scrollFade";

/**
 * Calls `changed` whenever the scroller's own size or one of its children's changes (a card that
 * grows or folds, a field that gains rows, the window resized), and once at the start: a
 * `ResizeObserver` on the scroller and each of its children, whose set a `MutationObserver`
 * follows as children come and go. Returns its stop.
 */
function onSizes(scroller: HTMLElement, changed: () => void): () => void {
  const sizes = new ResizeObserver(changed);
  const observeAll = () => {
    sizes.disconnect();
    sizes.observe(scroller);
    for (const child of scroller.children) {
      sizes.observe(child);
    }
  };
  const children = new MutationObserver(observeAll);
  observeAll();
  children.observe(scroller, { childList: true });
  return () => {
    children.disconnect();
    sizes.disconnect();
  };
}

/**
 * Starts the fade's animation again: `none`, a style read so the browser drops it, then the
 * stylesheet's again, a new animation on the scroller's timeline that resolves it afresh.
 */
function restartAnimation(fade: HTMLElement): void {
  fade.style.animationName = "none";
  void getComputedStyle(fade).animationName;
  fade.style.removeProperty("animation-name");
}

/**
 * The bottom fade's script half, by the browser's support (`fadeFollowsScroll`, asked at each mount).
 *
 * Where the CSS follows the scroll (`scroll-fade` in `index.css`), a scroll runs no script at all:
 * only a size change does. WebKitGTK 2.52 does not re-resolve a scroll timeline whose range changed
 * with no scroll (scrolled to the end, cards leave or the window grows until the column fits, and
 * the fade stayed at 0.8 to 0.99), so each size change restarts the fade's animation, at most once a
 * frame, by a direct write on the fade: no React state, no render. The flag stays false.
 *
 * Elsewhere the script drives it (the stylesheet's scroll-driven fade then shows nothing, and the
 * fade's `data-more-below` styles it): whether more of the scroller's content lies below what it
 * shows (`moreBelow`), kept true to its scroll by a passive listener and to its sizes. Measured once
 * before the first paint, so the fade is right from it. Each reads a few numbers; the state changes
 * only when the answer flips, so a scroll frame re-renders nothing. It lands a frame or more after
 * the scroll.
 */
export function useMoreBelow(scrollerRef: RefObject<HTMLElement | null>, fadeRef: RefObject<HTMLElement | null>): boolean {
  const [more, setMore] = useState(false);
  useLayoutEffect(() => {
    const scroller = scrollerRef.current;
    const fade = fadeRef.current;
    if (scroller === null || fade === null) {
      return;
    }
    if (fadeFollowsScroll((condition) => CSS.supports(condition))) {
      let frame = 0;
      const stop = onSizes(scroller, () => {
        if (frame === 0) {
          frame = requestAnimationFrame(() => {
            frame = 0;
            restartAnimation(fade);
          });
        }
      });
      return () => {
        stop();
        cancelAnimationFrame(frame);
      };
    }
    // The padding is read again only when a size changed (a breakpoint changes it), never per scroll.
    let paddingBottom = 0;
    const measure = () =>
      setMore(moreBelow({ scrollTop: scroller.scrollTop, clientHeight: scroller.clientHeight, scrollHeight: scroller.scrollHeight, paddingBottom }));
    const remeasure = () => {
      paddingBottom = parseFloat(getComputedStyle(scroller).paddingBottom) || 0;
      measure();
    };
    remeasure();
    const stop = onSizes(scroller, remeasure);
    scroller.addEventListener("scroll", measure, { passive: true });
    return () => {
      scroller.removeEventListener("scroll", measure);
      stop();
    };
  }, [scrollerRef, fadeRef]);
  return more;
}
