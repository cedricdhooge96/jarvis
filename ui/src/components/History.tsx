import { useId, useRef, useState, type ReactNode } from "react";
import type { HistoryLine, latestMessage } from "../model/messages";
import { useHistoryScroll } from "../hooks/useHistoryScroll";
import type { InboxId } from "../protocol/generated/InboxId";
import { readStored, writeStored } from "../store/stored";
import { Button } from "./ui/Button";
import { FoldToggle } from "./ui/FoldToggle";
import { Label } from "./ui/Label";
import { MonoChip } from "./ui/MonoChip";
import { Pane } from "./ui/Pane";
import { StateChip } from "./ui/StateChip";

/** Where the history's folded state is kept across reloads. */
export const HISTORY_COLLAPSED_KEY = "jarvisHud.historyCollapsed";

/** Folded unless the viewer opened it before: a fresh page starts folded. */
function readCollapsed(): boolean {
  return readStored(HISTORY_COLLAPSED_KEY) !== "false";
}

export type HistoryProps = {
  lines: readonly HistoryLine[];
  /** The user's latest message to the Item's agent, which the folded head names. */
  latest?: ReturnType<typeof latestMessage>;
  /** The Item is merged: the head ends with the green "Merged" chip (board 6.2). */
  merged?: boolean;
  /** Sends a message that was not delivered again (issue #86); without it, no Retry shows. */
  onRetry?: (message: InboxId) => void;
};

/**
 * The message composer's two places in the Item panel (board 5.14, P3 Task 17): its toggle, the first of the panel's
 * commands, and its box under the commands. The history box holds neither.
 */
export type ComposerSlot = { toggle: ReactNode; box: ReactNode };

/**
 * The history box: its head row with the +/− toggle, and its
 * lines, newest last. Folded, the head names the last line's
 * time, or where the latest message stands; a merged Item's head ends with the "Merged" chip (board 6.2). Without
 * lines the head alone stays. The folded state
 * is the viewer's, across panels and reloads.
 */
export function History({ lines, latest = null, merged = false, onRetry }: HistoryProps) {
  const [isCollapsed, setCollapsed] = useState(readCollapsed);
  const listId = useId();
  const listRef = useRef<HTMLOListElement>(null);
  useHistoryScroll(listRef, lines);
  const hasLines = lines.length > 0;

  function toggle() {
    const next = !isCollapsed;
    setCollapsed(next);
    writeStored(HISTORY_COLLAPSED_KEY, String(next));
  }

  return (
    <div className="flex flex-col gap-1.5 border-t border-edge pt-2" data-collapsed={isCollapsed ? "" : undefined}>
      <div className="flex min-h-6 items-center justify-between gap-2 *:first:w-0 *:first:flex-[1_1_0] *:first:overflow-hidden *:first:text-ellipsis *:first:whitespace-nowrap">
        <Label>{isCollapsed && hasLines ? <HeadText lines={lines} latest={latest} /> : "History"}</Label>
        {merged ? <MonoChip.Done>Merged</MonoChip.Done> : null}
        {hasLines ? (
          <FoldToggle
            expanded={!isCollapsed}
            onToggle={toggle}
            label={isCollapsed ? "Show history" : "Hide history"}
            controls={listId}
            data-action="toggle-history"
          />
        ) : null}
      </div>
      {hasLines ? (
        <Pane.Log ref={listRef} id={listId} aria-label="History" hidden={isCollapsed}>
          {lines.map((entry, index) => (
            // Two lines can say the same at the same minute: the place keys them.
            <HistoryItem key={index} entry={entry} onRetry={onRetry} />
          ))}
        </Pane.Log>
      ) : null}
    </div>
  );
}

/**
 * The folded head: where the latest message stands ("History · sent", the agent after it on a
 * desktop, as a narrow head cuts it), else the last line's time.
 */
function HeadText({ lines, latest }: { lines: readonly HistoryLine[]; latest: HistoryProps["latest"] }) {
  if (latest) {
    return (
      <>
        History · {latest.state.word}
        <span className="max-wide:hidden"> · you → {latest.agent}</span>
      </>
    );
  }
  return `History · last ${lines.at(-1)?.time ?? ""}`;
}

/** The word read in a mark's place: the step went through, or it failed. */
const MARK_WORDS = { ok: "done", bad: "failed" } as const;

/**
 * One line (`Pane.LogLine`, board 6.2): the time, the mark (✓ or ✗, an empty place of the same width with none), the
 * words. A message to the agent says who it went to, with a chip for where it stands, and Retry once it was not
 * delivered (issue #86).
 */
function HistoryItem({ entry, onRetry }: { entry: HistoryLine; onRetry: HistoryProps["onRetry"] }) {
  const marked = entry.mark ? { mark: entry.mark, word: MARK_WORDS[entry.mark] } : { mark: null };
  if (!entry.message) {
    return (
      <Pane.LogLine time={entry.time} {...marked}>
        {entry.line}
      </Pane.LogLine>
    );
  }
  const { agent, state, id } = entry.message;
  const chip = <StateChip tone={state.tone}>{state.chip}</StateChip>;
  const after =
    state.retry && onRetry ? (
      <span className="inline-flex items-center gap-2">
        {chip}
        <Button variant="danger" size="compact" data-action="retry-message" data-message={id} onClick={() => onRetry(id)}>
          Retry
        </Button>
      </span>
    ) : (
      chip
    );
  return (
    <Pane.LogLine time={entry.time} {...marked} data-kind="message" after={after}>
      <span className="text-accent">You → {agent}:</span> {entry.line}
    </Pane.LogLine>
  );
}
