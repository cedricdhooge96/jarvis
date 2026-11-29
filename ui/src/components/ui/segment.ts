import { PRESSED } from "./pressed";

/**
 * A joined option's look (board 5.1's `.seg span`, board 4.1's after-rating switch), one string per state, which
 * `FilterBar` and `Segmented`'s `joined` look compose whole: the checked option filled in the accent and raised over its
 * neighbours so its whole border shows; the others on no fill, their words muted.
 */
export const SEGMENT = {
  checked: `z-10 border-accent bg-accent text-fg-on-fill ${PRESSED.filled}`,
  unchecked: `border-edge bg-transparent text-fg-muted hover:border-accent-dim hover:text-fg ${PRESSED.accent}`,
} as const;
