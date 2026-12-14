import { useEffect, useRef, useState, type ReactNode } from "react";
import type { BatchChange } from "../hooks/useBatchChange";
import { useWide } from "../hooks/useWide";
import { boardErrorText } from "../model/banner";
import { keptAsOpened, listed, REFUSAL_SEEN_KEY, REPORTS_SHOWN_KEY, reportToOpen, seenNotes, shownReports, type BatchEntry, type BatchOpened } from "../model/batchMenu";
import type { ReportView } from "../model/batchReport";
import type { BatchId } from "../protocol/generated/BatchId";
import type { ItemId } from "../protocol/generated/ItemId";
import { readStored, writeStored } from "../store/stored";
import { BatchMenu } from "./BatchMenu";
import { BatchReport } from "./BatchReport";
import { Banner } from "./ui/Banner";
import { ChipToggle } from "./ui/ChipToggle";
import { IconButton } from "./ui/IconButton";
import { Label } from "./ui/Label";
import { CloseIcon } from "./ui/LineIcon";
import { Cluster, Stack } from "./ui/Stack";

/** How many closed refusal notes the viewer's storage keeps. */
const NOTES_KEPT = 20;

/**
 * A refusal Jarvis noted, framed as board 7.2 frames a failure (D17 U7 A): a red edge on a dark red fill, the words and
 * the ✕ that closes it for this viewer on one line.
 */
function ClosableNote({ onClose, children, ...div }: { onClose(): void; children: ReactNode; "data-part": string; "data-batch"?: string }) {
  return (
    <Banner as="div" tone="danger" {...div}>
      <Banner.Bar lead={<p>{children}</p>}>
        <IconButton aria-label="Close the note" icon={<CloseIcon />} onClick={onClose} />
      </Banner.Bar>
    </Banner>
  );
}

/** The id of a batch's opened part (its menu or its report): its chip's and its cog's `aria-controls`. */
export function batchPartId(base: string, batch: BatchId): string {
  return `${base}-${batch}`;
}

export type BatchesProps = {
  /** The batches with a chip, then the closed ones (`batchEntries`). */
  entries: readonly BatchEntry[];
  /** Each batch's report in the board's words (`reportView`), by batch: a done batch's, or a growing batch's all done for now. */
  reports: Readonly<Partial<Record<BatchId, ReportView>>>;
  /** The newest `newBatch` doc the engine refused (`refusedBatch`); null: none. */
  refusal: { id: string; text: string } | null;
  /** What of a batch is open (`BatchOpened`): the App holds it, as the cog over the hive opens a batch's menu. */
  opened: BatchOpened;
  onOpen(opened: BatchOpened): void;
  /** The ids its parts take (`batchPartId`), shared with the cogs over the hive. */
  partIds: string;
  writable: boolean;
  /** The batches' changes, shared with their menus (`useBatchChange`). */
  changes: BatchChange;
  /** Whether a Retry of `item` is on its way, or not taken yet (the Item panel's lock). */
  retrying(item: ItemId): boolean;
  onRetry(item: ItemId): void;
  copy(text: string): Promise<void>;
};

/**
 * The Batches list in the right column (D9 P3-F A, Ruling R19, issue #35): "Batches", a chip per batch that has a report
 * (green once done) or is closed (`listed`). A live batch's menu opens from the cog on its chip over the hive (issue
 * #35: the list was hard to find), so here a chip opens a done batch's report (board 6.3), a growing batch's all done
 * for now, or a closed batch's one action, Remove (issue #14, `BatchMenu`). A done batch's report opens by itself once
 * per viewer (`REPORTS_SHOWN_KEY`) and then scrolls into view once (D17 U2 C), as one opened from the batch's menu does;
 * its Close the batch closes it. Each batch's board error shows under the chips, and so do a refused change's note and a
 * refused new batch's (no refusal is silent); a remote tab has the same controls (the engine's gate takes a
 * `batchSettings` doc from a paired browser).
 */
export function Batches({ entries, reports, refusal, opened, onOpen, partIds, writable, changes, retrying, onRetry, copy }: BatchesProps) {
  // The refusal notes the viewer closed, by their doc's id.
  const [notesSeen, setNotesSeen] = useState(() => seenNotes(readStored(REFUSAL_SEEN_KEY)));
  const partId = (batch: BatchId) => batchPartId(partIds, batch);

  // A done batch's report opens by itself once per viewer, one at a time: the first one not opened yet, while no report
  // is open (two batches done overnight: the second opens once the first is folded). A batch is kept as opened only when
  // its report opens, by itself, from its chip or from its menu; the ids of batches gone are dropped then. Set while
  // rendering, as React keeps state from an earlier render; the viewer's storage follows in an effect.
  const [opensOnce, setOpensOnce] = useState(() => shownReports(readStored(REPORTS_SHOWN_KEY)));
  // The batches that may have a report: a closed batch (issue #14: listed for its Remove) has none.
  const reported = entries.filter((entry) => entry.word !== "closed");
  const [kept, setKept] = useState(false);
  // The report counted as opened last, by its key (a Reviews round's own), so one opened from the batch's menu is kept as
  // opened once, and the Reviews batch's next round counts again (`keptAsOpened`).
  const [counted, setCounted] = useState<string | null>(null);
  function keepOpened(key: string) {
    setOpensOnce(new Set([...[...opensOnce].filter((kept) => reported.some((entry) => entry.reportKey === kept)), key]));
    setKept(true);
    setCounted(key);
  }
  function openReport(batch: BatchId, reveal: boolean) {
    onOpen({ batch, part: "report", ...(reveal ? { reveal } : {}) });
  }
  // A report counts as open only while its batch is listed and not closed: Close the batch in it lets the next one open.
  const reportOpen = opened?.part === "report" && reported.some((entry) => entry.id === opened.batch);
  const openKey = reportOpen ? keptAsOpened(reported.find((entry) => entry.id === opened.batch)!) : null;
  if (openKey !== null && openKey !== counted) {
    keepOpened(openKey);
  }
  // D17 U2 C: a report that opens by itself, or from the batch's menu over the hive, keeps its place under Needs you
  // (R27) and scrolls into view once, by its nearest edge (a report already in view does not move), as P1's N1 brings
  // the fix rounds into view. One the viewer opens from its chip does not move the column. Ruling R49: on a phone U1's
  // "queue first" wins, so nothing scrolls there (the batch's green chip says it is done).
  const wide = useWide();
  const toOpen = reportOpen ? null : reportToOpen(entries, opensOnce);
  useEffect(() => {
    if (toOpen !== null) {
      onOpen({ batch: toOpen, part: "report", reveal: true });
    }
  }, [toOpen, onOpen]);
  useEffect(() => {
    if (kept) {
      writeStored(REPORTS_SHOWN_KEY, JSON.stringify([...opensOnce]));
    }
  }, [kept, opensOnce]);
  // The batch last brought into view: an effect run twice (React's StrictMode) scrolls once.
  const revealed = useRef<BatchId | null>(null);
  const reveal = opened?.part === "report" && opened.reveal === true ? opened.batch : null;
  useEffect(() => {
    if (reveal === null) {
      revealed.current = null;
      return;
    }
    if (revealed.current === reveal) {
      return;
    }
    revealed.current = reveal;
    if (wide) {
      document.getElementById(batchPartId(partIds, reveal))?.scrollIntoView({ block: "nearest" });
    }
  }, [reveal, partIds, wide]);

  /** Closes a refusal note for this viewer (its doc's id kept, the newest few only). */
  function closeNote(id: string) {
    const next = [...notesSeen.filter((seen) => seen !== id), id].slice(-NOTES_KEPT);
    writeStored(REFUSAL_SEEN_KEY, JSON.stringify(next));
    setNotesSeen(next);
  }
  const shownRefusal = refusal !== null && !notesSeen.includes(refusal.id) ? refusal : null;
  const chips = entries.filter(listed);
  const errors = entries.filter((entry) => entry.boardError !== null || (entry.note !== null && !notesSeen.includes(entry.note.id)));

  if (chips.length === 0 && errors.length === 0 && shownRefusal === null) {
    return null;
  }

  const shown = opened === null ? null : (entries.find((entry) => entry.id === opened.batch) ?? null);
  const report = shown && opened?.part === "report" ? reports[shown.id] : undefined;

  return (
    <section aria-label="Batches" data-part="batches">
      <Stack gap="normal">
        {chips.length === 0 ? null : (
          <Cluster>
            <Label tone="plain">Batches</Label>
            {chips.map((entry) => {
              const isOpen = opened?.batch === entry.id && (entry.word === "closed" ? opened.part === "menu" : opened.part === "report");
              return (
                <ChipToggle
                  key={entry.id}
                  tone={entry.tone}
                  label={entry.word === "all done for now" ? `${entry.label} · all done for now` : entry.label}
                  expanded={isOpen}
                  controls={partId(entry.id)}
                  data-batch={entry.id}
                  onToggle={() => (isOpen ? onOpen(null) : entry.word === "closed" ? onOpen({ batch: entry.id, part: "menu" }) : openReport(entry.id, false))}
                />
              );
            })}
          </Cluster>
        )}
        {entries.flatMap((entry) => [
          ...(entry.boardError === null
            ? []
            : [
                <Banner key={`${entry.id}-board`} tone="danger" data-part="batch-board-error" data-batch={entry.id}>
                  {entry.name}: {boardErrorText(entry.boardError)}
                </Banner>,
              ]),
          ...(entry.note === null || notesSeen.includes(entry.note.id)
            ? []
            : [
                <ClosableNote key={`${entry.id}-note`} onClose={() => closeNote(entry.note?.id ?? "")} data-part="batch-note" data-batch={entry.id}>
                  {entry.name}: Jarvis did not take the change: {entry.note.text}
                </ClosableNote>,
              ]),
        ])}
        {shownRefusal === null ? null : (
          <ClosableNote onClose={() => closeNote(shownRefusal.id)} data-part="batch-refused">
            {shownRefusal.text}
          </ClosableNote>
        )}
        {shown && report ? (
          <BatchReport
            view={report}
            id={partId(shown.id)}
            writable={writable}
            closing={shown.closing || changes.busy(shown.id)}
            retrying={retrying}
            onRetry={onRetry}
            onClose={() => void changes.change(shown.id, { close: true }, "Close the batch")}
            copy={copy}
          />
        ) : shown && opened?.part === "menu" && shown.word === "closed" ? (
          <BatchMenu entry={shown} id={partId(shown.id)} writable={writable} changes={changes} onReport={(batch) => openReport(batch, true)} />
        ) : null}
      </Stack>
    </section>
  );
}
