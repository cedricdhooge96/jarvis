/**
 * Columns that come as the width grows, at most two (issue #60; the maintainer, 2026-12-02: "Preferably 1 card
 * horizontally, max 2"). Each track is at least half the box less a gap, so a third never fits, and at least its
 * minimum, so a narrower box keeps fewer; never wider than the box on a phone.
 *
 * - `FIT_COLUMNS`: cards and blocks (`Pane.List` `columns="fit"`, Settings' machine cards; `Columns`, Limits' parts):
 *   50rem at least, so one in 1440's Settings and two from 2560 on.
 * - `PAIR_COLUMNS`: small boxes whose button sits beside its words (`ActionsList`): 30rem at least, so two in 1440's
 *   Settings already, one on a phone.
 */
export const FIT_COLUMNS = "grid-cols-[repeat(auto-fit,minmax(min(100%,max(--spacing(200),calc((100%_-_--spacing(8))/2))),1fr))]";
export const PAIR_COLUMNS = "grid-cols-[repeat(auto-fit,minmax(min(100%,max(--spacing(120),calc((100%_-_--spacing(8))/2))),1fr))]";
