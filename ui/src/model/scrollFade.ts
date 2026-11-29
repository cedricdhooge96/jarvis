/**
 * A scroller's vertical measures, as the DOM gives them (`Element.scrollTop`, `clientHeight`,
 * `scrollHeight`), and its bottom padding (the computed `padding-bottom`), which scrolls but holds
 * no content.
 */
export type ScrollMeasures = { scrollTop: number; clientHeight: number; scrollHeight: number; paddingBottom: number };

/**
 * Whether more of a scroller's content lies below what it shows: the bottom fade's one rule. A
 * scroller whose content fits, or one scrolled to its end, has none; nor has one whose only part
 * out of view is its own bottom padding (the hive's 34 px, the right column's 20 px). Less than a
 * pixel short is the end: a zoomed hive field scrolls in fractions of a pixel.
 */
export function moreBelow({ scrollTop, clientHeight, scrollHeight, paddingBottom }: ScrollMeasures): boolean {
  return scrollHeight - paddingBottom - clientHeight - scrollTop >= 1;
}

/**
 * The browser's support for the fade that follows the scroll by CSS alone: a named scroll timeline
 * hoisted to the column's frame (`timeline-scope`, the fade being the scroller's sibling), an
 * animation on it and its range. `ui/src/index.css` gates the CSS path with `@supports` on these
 * same words and the attribute's styling with `@supports not`, so no browser runs both paths, nor none.
 * One condition in parentheses, so `not` negates the whole of it.
 */
export const FADE_BY_SCROLL = "((timeline-scope: --scroll-fade) and (animation-timeline: --scroll-fade) and (animation-range: 0% 100%))";

/**
 * Whether the CSS drives the fade (`FADE_BY_SCROLL`), asked of the browser's `CSS.supports`; else
 * the script does, by `moreBelow`.
 */
export function fadeFollowsScroll(supports: (condition: string) => boolean): boolean {
  return supports(FADE_BY_SCROLL);
}
