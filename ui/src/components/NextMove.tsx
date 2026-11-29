import { useId, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { fixRounds, prLines } from "../model/prLines";
import { gateLabel, gateWordsOf, prMoveOf, type PrMove } from "../model/prMove";
import type { StoredItem } from "../model/types";
import { GateRing } from "./GateRing";
import { CheckRows } from "./ui/CheckRows";
import { FoldToggle } from "./ui/FoldToggle";
import { Ink } from "./ui/Ink";
import { Label } from "./ui/Label";
import { LineList } from "./ui/LineList";
import { MonoChip } from "./ui/MonoChip";
import { MoveBox } from "./ui/MoveBox";
import { NARROW_COLUMN_ONLY, NARROW_ONLY, WIDE_COLUMN_ONLY } from "./ui/shown";

export type NextMoveProps = {
  /** The selected Item; it shows only when it has a PR. */
  item: StoredItem;
};

/** The move sentence, its subject in the owner's colour. */
function Sentence({ move }: { move: PrMove }) {
  const rest = move.subject ? move.text.slice(move.subject.length) : move.text;
  return (
    <>
      {move.subject ? <Ink tone={move.tone}>{move.subject}</Ink> : null}
      {rest}
    </>
  );
}

/**
 * The selected Item's PR under the reactor (board 6.4, Ruling 2-R19). On a desktop: the big gate ring with "PR #<n>"
 * and the Item's number in its centre, the four lines (Conflicts, Checks, Review, Design) beside it, so the view fits
 * under the reactor at 900px (Ruling 2-R26), then the next-move box across both (its label, the owner's square chip
 * and the sentence; with no owner, a merged PR or gates not read yet, the sentence alone, unboxed). In a Run column
 * narrower than 440px (the 320px column of a 1280x800 window, Ruling 2-R32, board pr1280-a) all of it still fits
 * with nothing scrolled: a small ring holding "PR" over the PR's number, the Item's number under it, and each line's
 * label above its value, so a value has the column's width beside the mark. Its slot in `App` is the container
 * (`@container`). On a phone: one line (a mini ring and the PR's number), then the four lines and the box. A PR with
 * fix rounds (board 6.4, user-flow P1 Task 13) has a "<n> fix rounds" chip at the next move's end, in view at every
 * size (Decision D9 U1 B); a press opens the list under the box, "Fix rounds · n" over a mono box, and scrolls it into
 * view (the parity judge's N1: at 1440x900 it opens below the fold), and a second press folds it.
 */
export function NextMove({ item }: NextMoveProps) {
  const roundsId = useId();
  // The rounds' list opens for one Item: another Item selected starts folded.
  const [openFor, setOpenFor] = useState<string | null>(null);
  const roundsRef = useRef<HTMLDivElement>(null);
  const { pr } = item;
  if (!pr) {
    return null;
  }
  const words = gateWordsOf(pr);
  const move = prMoveOf(item);
  const number = `PR #${pr.number}`;
  // A PR whose head is in another repository (3A-U4) says so beside its number.
  const isFork = pr.fork === true;
  // Both rings' accessible name (the big one in a wide Run column, the small one in a narrow one).
  const ringLabel = `PR #${pr.number}${isFork ? ", a fork" : ""}: ${gateLabel(words)}`;
  // The chip's tone: whose move it is; none once merged or before the gates are read.
  const owner = move.chip && move.tone !== "merged" ? move.tone : null;
  const rounds = fixRounds(item);
  const isOpen = openFor === item.id;
  // Parity judge N1: on a desktop the list opens below the fold of the PR view's slot, so the press scrolls it into view
  // (its nearest edge: a list already in view does not move). The list shows first (`flushSync`), as React's docs scroll.
  const toggleRounds = () => {
    flushSync(() => setOpenFor(isOpen ? null : item.id));
    if (!isOpen) {
      roundsRef.current?.scrollIntoView({ block: "nearest" });
    }
  };
  return (
    <div
      data-testid={`gates-${item.id}`}
      className="flex flex-col gap-3 wide:grid wide:grid-cols-[auto_minmax(0,1fr)] wide:@max-pr-view:items-start wide:@max-pr-view:gap-x-3.5 wide:@max-pr-view:gap-y-2 wide:@min-pr-view:items-center wide:@min-pr-view:gap-x-4.5"
    >
      <div className={`relative flex size-33 flex-none ${WIDE_COLUMN_ONLY}`}>
        <GateRing words={words} kind="big" label={ringLabel} />
        <span
          className="absolute inset-0 flex flex-col items-center justify-center gap-0.5 font-mono text-base/[inherit]"
          aria-hidden="true"
        >
          <span>{number}</span>
          {[`#${item.n}`, isFork && "fork"].filter(Boolean).map((note) => (
            <span key={String(note)} className="text-xs text-fg-muted">
              {note}
            </span>
          ))}
        </span>
      </div>
      <div className={`flex-none flex-col items-center gap-1.5 pt-3 ${NARROW_COLUMN_ONLY}`}>
        <div className="relative size-18">
          <GateRing words={words} kind="small" label={ringLabel} />
          <span className="absolute inset-0 flex flex-col items-center justify-center font-mono" aria-hidden="true">
            <span className="text-xs/4 text-fg-muted">PR</span>
            <span className="text-sm/4">#{pr.number}</span>
          </span>
        </div>
        <Label>
          of #{item.n}
          {isFork ? " · fork" : null}
        </Label>
      </div>
      <div className={`gates-line flex items-center gap-2.5 text-sm leading-snug ${NARROW_ONLY}`}>
        <GateRing words={words} kind="mini" label={gateLabel(words)} />
        <p className="font-mono">
          {number}
          {isFork ? " · fork" : null}
        </p>
      </div>
      <CheckRows rows={prLines(item)} ground="panel" layout="fit" />
      <MoveBox data-part="next-move" place="pr-view" look={owner ? "boxed" : "bare"}>
        {owner ? (
          <>
            <Label>Next move</Label>
            <MonoChip.Owner tone={owner}>{move.chip}</MonoChip.Owner>
          </>
        ) : null}
        <p className="min-w-0">
          <Sentence move={move} />
        </p>
        {rounds ? (
          <FoldToggle.Chip
            expanded={isOpen}
            onToggle={toggleRounds}
            label={rounds.count}
            controls={roundsId}
            data-action="toggle-fix-rounds"
          />
        ) : null}
      </MoveBox>
      {rounds ? (
        <LineList
          ref={roundsRef}
          id={roundsId}
          hidden={!isOpen}
          data-part="fix-rounds"
          place="pr-view"
          label={rounds.label}
          lines={rounds.lines}
        />
      ) : null}
    </div>
  );
}
