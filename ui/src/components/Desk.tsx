import { useId, useState, type KeyboardEvent, type ReactNode } from "react";
import { useWide } from "../hooks/useWide";
import { deskRowsShown, type DeskRow, type DeskView } from "../model/desk";
import type { ItemId } from "../protocol/generated/ItemId";
import type { QuestionId } from "../protocol/generated/QuestionId";
import { Button } from "./ui/Button";
import { DeskList } from "./ui/DeskList";
import { Ink } from "./ui/Ink";
import { Label } from "./ui/Label";
import { MonoChip } from "./ui/MonoChip";
import { NARROW_ONLY, WIDE_ONLY } from "./ui/shown";

export type DeskProps = {
  view: DeskView;
  /** The Review card the column shows: its row is marked. */
  focused: QuestionId | null;
  writable: boolean;
  /** Whether a row's command is on its way (`<type>-<item>`): its buttons are locked. */
  sending: (key: string) => boolean;
  /** A row's press: its card comes up in Needs you. */
  onPressRow: (row: DeskRow) => void;
  onOutOfLane: (item: ItemId) => void;
  onSkip: (item: ItemId) => void;
  /** APPROVE n's press: it asks the confirm card, or brings an open one up; null where the HUD may not ask it (locked). */
  onApprove: (() => void) | null;
  /** "Open cards on: Sprint · 2", the other batches with open cards; null for none. */
  elsewhere: ReactNode;
};

/**
 * The first control of the nearest row after (`step` 1) or before (-1) the row that holds `from`, in `list`: a row with
 * no control (a merged one with no card) is passed, so every row after it stays in reach of the keys.
 */
function rowControl(list: HTMLElement, from: Element, step: 1 | -1): HTMLElement | null {
  const rows = [...list.querySelectorAll<HTMLElement>("[data-part=desk-row]")];
  const at = rows.findIndex((row) => row.contains(from));
  const ahead = step === 1 ? rows.slice(at + 1) : rows.slice(0, Math.max(at, 0)).reverse();
  return ahead.map((row) => row.querySelector<HTMLElement>("button")).find((control) => control !== null) ?? null;
}

/**
 * The desk under the Reviews chip (boards R.3 and R.4): FAST LANE with APPROVE n, ONE AT A TIME oldest first, and
 * AFTER YOUR ANSWER folded. Keys: the arrows move between rows, Space takes a lane row out of the lane, Enter presses the
 * focused button; no letter key does anything.
 */
export function Desk({ view, focused, writable, sending, onPressRow, onOutOfLane, onSkip, onApprove, elsewhere }: DeskProps) {
  const wide = useWide();
  const [open, setOpen] = useState({ lane: false, oneAtATime: false, answered: false, answeredRows: false });
  const caps = deskRowsShown({ wide, answeredOpen: open.answered });
  const shown = { lane: caps.lane, oneAtATime: caps.oneAtATime, answeredRows: caps.answered };
  const answeredId = useId();
  const toggle = (part: keyof typeof open) => setOpen((was) => ({ ...was, [part]: !was[part] }));

  function onKeyDown(event: KeyboardEvent<HTMLElement>) {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") {
      return;
    }
    const next = rowControl(event.currentTarget, event.target as Element, event.key === "ArrowDown" ? 1 : -1);
    if (next) {
      event.preventDefault();
      next.focus();
    }
  }

  function row(each: DeskRow) {
    const locked = !writable || sending(`skip-${each.id}`) || sending(`outOfLane-${each.id}`);
    const line = (
      <>
        {each.line}
        {each.hold ? <Ink tone="attention">{each.hold}</Ink> : null}
        {each.hold && each.proposed ? " " : null}
        {each.proposed}
      </>
    );
    const [lead, hold] = each.phoneHold ? [each.phoneLine.slice(0, each.phoneLine.lastIndexOf(" · ") + 3), each.phoneLine.slice(each.phoneLine.lastIndexOf(" · ") + 3)] : [each.phoneLine, null];
    return (
      <DeskList.Row
        key={each.id}
        data-item={each.id}
        focused={each.question !== null && each.question === focused}
        title={each.title}
        place={each.place}
        line={line}
        phoneLine={
          <>
            {lead}
            {hold === null ? null : <Ink tone="attention">{hold}</Ink>}
          </>
        }
        word={each.word ? <MonoChip.Word look={each.word.look} word={each.word.word} sub={each.word.sub} /> : undefined}
        {...(each.question === null ? {} : { onPress: () => onPressRow(each), pressLabel: `Show the card of ${each.place}` })}
        onKeyDown={
          each.outOfLane
            ? (event) => {
                // Space on Skip stays Skip's own press.
                if (event.key === " " && (event.target as HTMLElement).dataset["action"] !== "desk-skip") {
                  event.preventDefault();
                  if (!locked) {
                    onOutOfLane(each.id);
                  }
                }
              }
            : undefined
        }
        actions={
          <>
            {each.outOfLane ? (
              <Button variant="dim" size="compact" disabled={locked} data-action="out-of-lane" onClick={() => onOutOfLane(each.id)}>
                Not in the lane
              </Button>
            ) : null}
            {each.skip ? (
              <Button variant="dim" size="compact" disabled={locked} data-action="desk-skip" onClick={() => onSkip(each.id)}>
                Skip
              </Button>
            ) : null}
          </>
        }
      />
    );
  }

  function rows(part: keyof typeof shown, list: readonly DeskRow[], more: (left: readonly DeskRow[]) => string) {
    const cap = shown[part];
    const left = list.slice(cap);
    return (
      <>
        <DeskList.Rows>{(open[part] ? list : list.slice(0, cap)).map(row)}</DeskList.Rows>
        {left.length > 0 ? (
          <DeskList.More>
            <Button variant="quiet" aria-expanded={open[part]} onClick={() => toggle(part)}>
              {open[part] ? "Show fewer" : more(left)}
            </Button>
          </DeskList.More>
        ) : null}
      </>
    );
  }

  const approve = view.approve > 0 ? (
    <Button
      variant="attention-primary"
      size="compact"
      aria-pressed={view.laneCard !== null}
      disabled={onApprove === null || !writable}
      data-action="approve-lane"
      onClick={onApprove ?? undefined}
    >
      {`Approve ${view.approve}`}
    </Button>
  ) : undefined;

  return (
    <div className="flex min-h-0 flex-col gap-3" data-part="desk">
      {/* Board R.3's phone: the head and the other batches' cards over the list. */}
      {view.head !== null || elsewhere !== null ? (
        <div className={`flex flex-col items-start gap-0.5 ${NARROW_ONLY}`}>
          {view.head === null ? null : <Label tone="accent">{view.head}</Label>}
          {elsewhere}
        </div>
      ) : null}
      <DeskList aria-label="Review desk" onKeyDown={onKeyDown}>
        <div className={WIDE_ONLY}>
          <DeskList.Top>
            {view.head === null ? null : <Label tone="accent">{view.head}</Label>}
            <span className="flex-1" />
            {elsewhere}
          </DeskList.Top>
        </div>
        {/* Board R.4's phone leaves an empty lane out. */}
        <div className={view.lane.length === 0 ? WIDE_ONLY : undefined}>
          <DeskList.Section
            label={`Fast lane · ${view.lane.length}`}
            note={laneNote(view)}
            noteTone={view.laneCard === null && view.result !== null ? "attention" : "muted"}
            action={approve}
          />
          {rows("lane", view.lane, (left) => `+ ${left.length} more in the lane`)}
        </div>
        <DeskList.Section label={`One at a time · ${view.oneAtATime.length}`} note="Oldest first. A press on a row moves NEEDS YOU to its card." />
        {rows("oneAtATime", view.oneAtATime, (left) => (wide ? `+ ${left.length} more, oldest first` : `+ ${left.length} more`))}
        {view.answered.length > 0 ? (
          <>
            <DeskList.Fold label={`After your answer · ${view.answered.length}`} note="Their words come from the followed PR." expanded={open.answered} onToggle={() => toggle("answered")} controls={answeredId} />
            <div id={answeredId} hidden={!open.answered}>
              {open.answered ? rows("answeredRows", view.answered, answeredMore) : null}
            </div>
          </>
        ) : null}
        <DeskList.Keys>Arrows move · Space: out of the lane · Enter: the focused button · no letter key</DeskList.Keys>
      </DeskList>
    </div>
  );
}

/** Board R.4's line after the answered rows: a few named with their words, else their count. */
function answeredMore(left: readonly DeskRow[]): string {
  const words = (each: DeskRow) => (each.word === null ? each.place : `${each.place} ${each.word.word.charAt(0)}${each.word.word.slice(1).toLowerCase()}${each.word.sub === null ? "" : ` · ${each.word.sub}`}`);
  return left.length <= 3 ? `+ ${left.length} more: ${left.map(words).join(", ")}` : `+ ${left.length} more`;
}

/** The lane's line (board R.7): the open card holds the set, then the last confirm's result, then what puts a row here. */
function laneNote(view: DeskView): string {
  if (view.laneCard !== null) {
    return "The set waits on the confirm card.";
  }
  return view.result ?? (view.lane.length === 0 ? "No row waits in the lane." : "Facts put a row here. The read can only take a row out.");
}
