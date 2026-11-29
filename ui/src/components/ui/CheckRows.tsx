import type { CheckMark, CheckRow } from "../../model/mergeCard";
import { Mark } from "./Mark";
import { recipe } from "./recipe";

/*
 * Check rows (board 6.1, the MERGE? card's four lines): a mark, a label and a value on each row, a 1px rule above
 * each. A mark is never its colour alone: each has its sign and a visually hidden word.
 */

/** The word assistive technology reads in each mark's place (`Mark` draws the sign). */
const WORDS: Record<CheckMark, string> = { ok: "passes", warn: "check this", run: "runs", wait: "waits", off: "off", bad: "fails" };

/*
 * The layout: `inline`, the label beside its value; `fit`, the same from 440px, but in a desktop container narrower
 * than that (the PR view in the 320px Run column, Ruling 2-R32) the label above its value: a grid of the mark and a
 * column of two lines, each row at least 34px (board pr1280-a), so the value has the whole width beside the mark.
 * Every row's three parts stay its direct children; a phone keeps `inline`.
 */
const NARROW = {
  row: "wide:@max-pr-view:grid wide:@max-pr-view:min-h-8.5 wide:@max-pr-view:grid-cols-[auto_minmax(0,1fr)] wide:@max-pr-view:content-center wide:@max-pr-view:items-center wide:@max-pr-view:gap-x-2 wide:@max-pr-view:gap-y-0 wide:@max-pr-view:py-0 wide:@max-pr-view:[&>:first-child]:row-span-2",
  label: "wide:@max-pr-view:w-auto wide:@max-pr-view:leading-3.5",
  value: "wide:@max-pr-view:leading-4.5",
} as const;

/** A row and its rule, in the ground's edge colour: the merge card's green edge, or a panel's edge. */
const row = recipe({
  base: "flex items-baseline gap-2.5 border-t py-1.5 text-sm",
  variants: { ground: { merge: "border-state-merge-edge", panel: "border-edge" }, layout: { inline: "", fit: NARROW.row } },
  defaults: { ground: "panel", layout: "inline" },
});

/**
 * A value's colour: a warn row's in the attention colour, a failing row's in the danger colour, an off row's muted
 * (board 6.4's "off in this flow"); else the text's.
 */
const value = recipe({
  // A value wraps at its words; a word breaks only when it alone is wider than the line.
  base: "min-w-0 [overflow-wrap:break-word]",
  variants: {
    mark: { ok: "", warn: "text-attention", run: "", wait: "", off: "text-fg-muted", bad: "text-danger" },
    layout: { inline: "", fit: NARROW.value },
  },
  defaults: { mark: "ok", layout: "inline" },
});

/** A label: mono capitals at one width; in the text colour on the MERGE? card (board 6.1), muted on a panel (6.4). */
const label = recipe({
  base: "w-22.5 flex-none font-mono text-xs tracking-widest uppercase",
  variants: { ground: { merge: "text-fg", panel: "text-fg-muted" }, layout: { inline: "", fit: NARROW.label } },
  defaults: { ground: "panel", layout: "inline" },
});

export type CheckRowsProps = {
  rows: readonly CheckRow[];
  /** What the rows lie on: the MERGE? card (`merge`) or a panel (`panel`); it picks the rules' colour. */
  ground: "merge" | "panel";
  /** `inline` (default): each label beside its value; `fit`: above it in a desktop container narrower than 440px. */
  layout?: "inline" | "fit";
};

/** A list of check rows: the mark's sign (its word hidden), the label in mono capitals at one width, the value. */
export function CheckRows({ rows, ground, layout = "inline" }: CheckRowsProps) {
  return (
    <ul className="flex list-none flex-col p-0">
      {rows.map(({ mark, label: name, value: text }, index) => (
        // Two rows may share a label: its place keys it too.
        <li key={`${index}-${name}`} className={row({ ground, layout })}>
          <Mark mark={mark} word={WORDS[mark]} />
          <span className={label({ ground, layout })}>{name}</span>
          <span className={value({ mark, layout })}>{text}</span>
        </li>
      ))}
    </ul>
  );
}
