import type { CheckMark } from "../../model/mergeCard";

/*
 * A row's mark (board 6.1's check rows, board 6.2's history): a sign in its colour, one width, with the word
 * assistive technology reads in its place. A mark is never its colour alone: each has its sign. No mark keeps
 * the same empty place, so the words after it line up.
 */

/** Each mark's sign and colour. */
const MARKS: Record<CheckMark, { sign: string; ink: string }> = {
  ok: { sign: "✓", ink: "text-success" },
  warn: { sign: "!", ink: "text-attention" },
  run: { sign: "◌", ink: "text-progress" },
  wait: { sign: "…", ink: "text-fg-muted" },
  off: { sign: "–", ink: "text-fg-muted" },
  bad: { sign: "✗", ink: "text-danger" },
};

/** The mark's place: one width, the sign in its middle. */
const PLACE = "inline-block w-4 flex-none text-center";

export type MarkProps =
  /** What the row says: passes, check this, runs, waits, off, fails; and the word read in the sign's place ("passes", "done"). */
  | { mark: CheckMark; word: string }
  /** No mark: an empty place, nothing to read. */
  | { mark: null; word?: never };

/** The sign (hidden from assistive technology) and its word (shown only to it); with no mark, an empty place. */
export function Mark({ mark, word }: MarkProps) {
  if (mark === null) {
    return <span className={PLACE} aria-hidden="true" />;
  }
  return (
    <span className={`${PLACE} ${MARKS[mark].ink}`} data-mark={mark}>
      <span aria-hidden="true">{MARKS[mark].sign}</span>
      <span className="sr-only">{word}</span>
    </span>
  );
}
