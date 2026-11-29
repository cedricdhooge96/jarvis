import { useRef, type ComponentProps, type CSSProperties } from "react";
import type { CustomProperties } from "../../model/geometry";
import { useMoreBelow } from "../../hooks/useMoreBelow";
import { recipe } from "./recipe";

/**
 * The frame: the column's place in the HUD grid (its flex share and the negative margins that run
 * the scroller to the window's edges, spec item 12), and the box the fade is drawn in. It clips
 * nothing, so an edge cell's glow is cut by no box but the scroller's padding box. On the phone it
 * is `contents`: the scroller is the page's flex item, as before, and the page scrolls. It holds the
 * scroller's bottom padding (`--scroll-pad-end`: the scroller's padding and the fade's range read
 * it) and hoists the scroller's timeline to the fade (`scroll-fade-scope`).
 */
const frame = recipe({
  base: "relative flex flex-col scroll-fade-scope max-wide:contents",
  variants: {
    place: {
      hive: "[--scroll-pad-end:--spacing(8.5)] wide:min-h-0 wide:flex-[1_1_0] wide:-mr-7 wide:-mb-5 wide:-ml-8",
      right: "[--scroll-pad-end:--spacing(5)] wide:min-h-0 wide:flex-[1_1_auto] wide:-mt-3 wide:-mr-8 wide:-mb-5 wide:-ml-3",
    },
  },
  defaults: { place: "right" },
});

/**
 * The scroller: it fills the frame and carries the page's padding inside (the hive's 14 px top too),
 * so content scrolls under the window's edge and an edge cell's glow has room; the right column's 12 px on the left and
 * the top, taken back by the frame's margins out of the gaps around the column, are a waiting card's glow
 * (`card-glow`, 12 px), which an `overflow-y: auto` box would else cut flat on both axes; its bottom scroll
 * padding brings a focused cell or card up clear of the fade, as far as the content's end. No scrollbar is
 * drawn nor takes width (`scrollbar-none`); the wheel, touch and the keyboard on a focused cell or
 * card scroll it. It names its scroll timeline, which the fade follows (`scroll-fade-source`).
 */
const scroller = recipe({
  base: "relative scrollbar-none scroll-fade-source",
  variants: {
    place: {
      hive: "overflow-x-hidden overflow-y-auto wide:min-h-0 wide:flex-1 wide:pt-3.5 wide:pr-7 wide:pb-(--scroll-pad-end) wide:pl-8 wide:scroll-pb-(--scroll-pad-end) max-wide:order-5 max-wide:mx-auto max-wide:w-fit max-wide:overflow-visible",
      right: "flex min-w-0 flex-col gap-3 wide:min-h-0 wide:flex-[1_1_auto] wide:overflow-y-auto wide:pt-3 wide:pr-8 wide:pb-(--scroll-pad-end) wide:pl-3 wide:scroll-pb-(--scroll-pad-end)",
    },
  },
  defaults: { place: "right" },
});

/**
 * The bottom fade: an overlay in the page's colour over the scroller's last 20 px (no taller than
 * the right column's `scroll-pb-5`, so a card brought into view is never under it), shown only while
 * more lies below: by the scroll timeline where the browser has one, else by the script's
 * `data-more-below` (`scroll-fade` in `index.css`). Over a hovered cell (`z-index: 2`), under a
 * tooltip (`z-50`, and the top layer); it takes no pointer. Not a mask on the scroller, which would
 * cut the glows. None on the phone.
 */
const FADE = "pointer-events-none absolute inset-x-0 bottom-0 z-10 h-5 bg-linear-to-t from-surface-page scroll-fade max-wide:hidden";

export type ScrollAreaProps = Omit<ComponentProps<"div">, "className" | "style" | "ref"> & {
  /**
   * Which column: the hive's, or the right one, which scrolls as one (the next-day strip, the Item or request panel
   * and the Questions), so a tall panel on a short window cuts no card out of reach.
   */
  place: "hive" | "right";
  /** The hive's measured width (`--hive-width`), which its field reads. */
  style?: CustomProperties;
};

/**
 * A HUD column that scrolls to the window's edges (spec item 12) with no scrollbar and a small fade
 * at its bottom while more lies below (the user's look, point 10): the hive and the right column. The
 * caller's `data-*` and `aria-*` go on the scroller, the element that scrolls.
 */
export function ScrollArea({ place, style, children, ...rest }: ScrollAreaProps) {
  const ref = useRef<HTMLDivElement>(null);
  const fadeRef = useRef<HTMLSpanElement>(null);
  const more = useMoreBelow(ref, fadeRef);
  return (
    <div className={frame({ place })}>
      <div ref={ref} {...rest} className={scroller({ place })} style={style as CSSProperties | undefined}>
        {children}
      </div>
      <span ref={fadeRef} aria-hidden="true" data-part="scroll-fade" data-more-below={more ? "" : undefined} className={FADE} />
    </div>
  );
}
