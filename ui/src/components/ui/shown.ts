/* Which screens a part shows on: each a complete static string, so Tailwind's scanner finds it. */

/** A desktop-only part. */
export const WIDE_ONLY = "max-wide:hidden";

/** A phone-only part. */
export const NARROW_ONLY = "wide:hidden";

/** The media query of the three-column desktop, `--breakpoint-wide` (`index.css`): a script's `wide:`. */
export const WIDE_QUERY = "(min-width: 75rem)";

/*
 * Which Run column a part of the PR view shows in: its slot is a width container (`@container`), and below 440px
 * (the 320px column of a 1280x800 window) the view takes its narrow layout (Ruling 2-R32). Desktop only: a phone
 * shows neither.
 */

/** A part of the PR view shown in a Run column from 440px wide. */
export const WIDE_COLUMN_ONLY = "max-wide:hidden wide:@max-pr-view:hidden";

/** A part of the PR view shown in a Run column narrower than 440px (a flex box). */
export const NARROW_COLUMN_ONLY = "hidden wide:@max-pr-view:flex";
