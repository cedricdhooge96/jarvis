/**
 * Columns that come as the width grows (issue #60): as many as fit at 30rem at least each (one on a phone, two in
 * 1440's Settings, four in 2560's, six in 3440's), sharing the width, never wider than the box on a phone. `Columns`,
 * `Pane.List` (`columns="fit"`, Settings' machine cards) and `ActionsList` share it, so a part laid out by it adds columns at the
 * same widths everywhere.
 */
export const FIT_COLUMNS = "grid-cols-[repeat(auto-fit,minmax(min(100%,--spacing(120)),1fr))]";
