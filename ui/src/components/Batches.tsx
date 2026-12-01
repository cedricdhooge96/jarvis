import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { useSendLock } from "../hooks/useSendLock";
import { useWide } from "../hooks/useWide";
import { boardErrorText } from "../model/banner";
import { AGENTS_AT_ONCE } from "../model/batches";
import { closeWords, NEW_ITEMS_OPTIONS, REFUSAL_SEEN_KEY, removeWords, REPORTS_SHOWN_KEY, reportToOpen, seenNotes, shownReports, type BatchEntry } from "../model/batchMenu";
import type { ReportView } from "../model/batchReport";
import { inboxBatchSettings } from "../model/inboxDocs";
import type { BatchId } from "../protocol/generated/BatchId";
import type { ItemId } from "../protocol/generated/ItemId";
import type { NewItems } from "../protocol/generated/NewItems";
import { readStored, writeStored } from "../store/stored";
import { BatchReport } from "./BatchReport";
import { sendDoc, type Send } from "./send";
import { Banner } from "./ui/Banner";
import { Button } from "./ui/Button";
import { ChipToggle } from "./ui/ChipToggle";
import { ConfirmDialog } from "./ui/ConfirmDialog";
import { IconButton } from "./ui/IconButton";
import { Label } from "./ui/Label";
import { CloseIcon } from "./ui/LineIcon";
import { Pane } from "./ui/Pane";
import { Segmented } from "./ui/Segmented";
import { Cluster, Stack } from "./ui/Stack";
import { Stepper } from "./ui/Stepper";
import { Switch } from "./ui/Switch";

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

/** What shows under the chips: one batch's menu, or its report. */
type Opened = { batch: BatchId; part: "menu" | "report" } | null;

export type BatchesProps = {
  /** The batches with a chip (`batchEntries`). */
  entries: readonly BatchEntry[];
  /** Each batch's report in the board's words (`reportView`), by batch: a done batch's, or a growing batch's all done for now. */
  reports: Readonly<Partial<Record<BatchId, ReportView>>>;
  /** The newest `newBatch` doc the engine refused (`refusedBatch`); null: none. */
  refusal: { id: string; text: string } | null;
  writable: boolean;
  send: Send;
  now(): number;
  onNotice(text: string | null): void;
  /** A change went through: the HUD says so. */
  onSent(): void;
  /** Whether a Retry of `item` is on its way, or not taken yet (the Item panel's lock). */
  retrying(item: ItemId): boolean;
  onRetry(item: ItemId): void;
  copy(text: string): Promise<void>;
};

/**
 * The Batches list in the right column (D9 P3-F A, Ruling R19): "Batches", a chip per batch (green once done), each
 * opening that batch's own menu (board 4.3's "later the batch's own menu": agents at once 1 to 4, the rule for new
 * Items, Close; each change one `batchSettings` doc that acts at once, not staged: this is no Settings page) or, for a
 * done batch, its report (board 6.3). A done batch's report opens by itself once per viewer (`REPORTS_SHOWN_KEY`) and
 * then scrolls into view once (D17 U2 C); a
 * growing batch all done for now opens its report on Close, whose Close the batch closes it. Close asks first while
 * Items are not done (Ruling R16: they go on as loose work). Each batch's board error shows under the chips, and so do
 * a refused change's note and a refused new batch's (no refusal is silent); a remote tab has the same controls (the
 * engine's gate takes a `batchSettings` doc from a paired browser). Issue #14: Close says what stops and what goes on,
 * and offers to drop the open Questions of the Items that did not start (they stay in the closed batch); a closed
 * batch's chip opens its one action, Remove, which asks first (its Items, their Questions and its report leave Jarvis;
 * GitHub is not touched).
 */
export function Batches({ entries, reports, refusal, writable, send, now, onNotice, onSent, retrying, onRetry, copy }: BatchesProps) {
  const [opened, setOpened] = useState<Opened>(null);
  const [asking, setAsking] = useState<BatchEntry | null>(null);
  // Issue #14: whether the close asked drops the open Questions of the Items that did not start.
  const [dropQuestions, setDropQuestions] = useState(false);
  const [removing, setRemoving] = useState<BatchEntry | null>(null);
  // The refusal notes the viewer closed, by their doc's id.
  const [notesSeen, setNotesSeen] = useState(() => seenNotes(readStored(REFUSAL_SEEN_KEY)));
  const lock = useSendLock();
  const closeFocus = useRef<HTMLButtonElement>(null);
  const removeFocus = useRef<HTMLButtonElement>(null);
  const baseId = useId();
  const partId = (batch: BatchId) => `${baseId}-${batch}`;

  // A done batch's report opens by itself once per viewer, one at a time: the first one not opened yet, while no report
  // is open (two batches done overnight: the second opens once the first is folded). A batch is kept as opened only when
  // its report opens, by itself or from its chip; the ids of batches gone are dropped then. Set while rendering, as
  // React keeps state from an earlier render; the viewer's storage follows in an effect.
  const [opensOnce, setOpensOnce] = useState(() => shownReports(readStored(REPORTS_SHOWN_KEY)));
  // The batches that may have a report: a closed batch (issue #14: listed for its Remove) has none.
  const reported = entries.filter((entry) => entry.word !== "closed");
  const [kept, setKept] = useState(false);
  function openReport(batch: BatchId) {
    setOpensOnce(new Set([...[...opensOnce].filter((id) => reported.some((entry) => entry.id === id)), batch]));
    setKept(true);
    setOpened({ batch, part: "report" });
  }
  // A report counts as open only while its batch is listed and not closed: Close the batch in it lets the next one open.
  const reportOpen = opened?.part === "report" && reported.some((entry) => entry.id === opened.batch);
  // D17 U2 C: a report that opens by itself keeps its place under Needs you (R27) and scrolls into view once, by its
  // nearest edge (a report already in view does not move), as P1's N1 brings the fix rounds into view. One the viewer
  // opens from its chip does not move the column. Ruling R49: on a phone U1's "queue first" wins, so nothing scrolls
  // there (the batch's green chip says it is done).
  const wide = useWide();
  const [reveal, setReveal] = useState<BatchId | null>(null);
  const toOpen = reportOpen ? null : reportToOpen(entries, opensOnce);
  if (toOpen !== null) {
    openReport(toOpen);
    setReveal(toOpen);
  }
  useEffect(() => {
    if (kept) {
      writeStored(REPORTS_SHOWN_KEY, JSON.stringify([...opensOnce]));
    }
  }, [kept, opensOnce]);
  // The batch last brought into view: an effect run twice (React's StrictMode) scrolls once.
  const revealed = useRef<BatchId | null>(null);
  useEffect(() => {
    if (reveal === null || revealed.current === reveal) {
      return;
    }
    revealed.current = reveal;
    if (wide) {
      document.getElementById(`${baseId}-${reveal}`)?.scrollIntoView({ block: "nearest" });
    }
    setReveal(null);
  }, [reveal, baseId, wide]);

  /** Closes a refusal note for this viewer (its doc's id kept, the newest few only). */
  function closeNote(id: string) {
    const next = [...notesSeen.filter((seen) => seen !== id), id].slice(-NOTES_KEPT);
    writeStored(REFUSAL_SEEN_KEY, JSON.stringify(next));
    setNotesSeen(next);
  }
  const shownRefusal = refusal !== null && !notesSeen.includes(refusal.id) ? refusal : null;

  if (entries.length === 0 && shownRefusal === null) {
    return null;
  }

  async function change(entry: BatchEntry, fields: { agentsAtOnce?: number; newItems?: NewItems; close?: boolean; dropQuestions?: boolean; remove?: boolean }, what: string) {
    if (!writable || !lock.start(entry.id)) {
      return;
    }
    const sent = await sendDoc(send, inboxBatchSettings(entry.id, fields, now()), what, onNotice);
    lock.finish(entry.id);
    if (sent) {
      onSent();
    }
  }

  /** Close in the menu: a growing batch all done for now shows its report first; Items not done ask first. */
  function close(entry: BatchEntry) {
    if (entry.report === "on-close") {
      setOpened({ batch: entry.id, part: "report" });
      return;
    }
    if (closeWords(entry.leaving, false) !== null) {
      setDropQuestions(false);
      setAsking(entry);
      return;
    }
    void change(entry, { close: true }, "Close the batch");
  }

  const shown = opened === null ? null : (entries.find((entry) => entry.id === opened.batch) ?? null);
  const report = shown && opened?.part === "report" ? reports[shown.id] : undefined;

  return (
    <section aria-label="Batches" data-part="batches">
      <Stack gap="normal">
        <Cluster>
          <Label tone="plain">Batches</Label>
          {entries.map((entry) => {
            const part = entry.report === "shown" ? "report" : "menu";
            const isOpen = opened?.batch === entry.id;
            return (
              <ChipToggle
                key={entry.id}
                tone={entry.tone}
                label={entry.word === "all done for now" ? `${entry.label} · all done for now` : entry.label}
                expanded={isOpen}
                controls={partId(entry.id)}
                data-batch={entry.id}
                onToggle={() => (isOpen ? setOpened(null) : part === "report" ? openReport(entry.id) : setOpened({ batch: entry.id, part }))}
              />
            );
          })}
        </Cluster>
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
            closing={shown.closing || lock.has(shown.id)}
            retrying={retrying}
            onRetry={onRetry}
            onClose={() => void change(shown, { close: true }, "Close the batch")}
            copy={copy}
          />
        ) : shown && opened?.part === "menu" && shown.word === "closed" ? (
          <Pane as="div" id={partId(shown.id)} data-part="batch-menu" data-batch={shown.id}>
            <Pane.Label>{shown.name} · closed</Pane.Label>
            <Pane.Actions>
              <Button
                ref={removeFocus}
                data-action="remove-batch"
                data-batch={shown.id}
                disabled={!writable || shown.removing || lock.has(shown.id)}
                onClick={() => setRemoving(shown)}
              >
                {shown.removing ? "Removing…" : "Remove the batch"}
              </Button>
            </Pane.Actions>
          </Pane>
        ) : shown && opened?.part === "menu" ? (
          <Pane as="div" id={partId(shown.id)} data-part="batch-menu" data-batch={shown.id}>
            <Pane.Label>
              {shown.name}
              {shown.word === null ? "" : ` · ${shown.word}`}
            </Pane.Label>
            <Stepper
              value={shown.agentsAtOnce}
              min={AGENTS_AT_ONCE.min}
              max={AGENTS_AT_ONCE.max}
              onChange={(agentsAtOnce) => void change(shown, { agentsAtOnce }, "Agents at once")}
              label="Agents at once"
              labelLook="row"
            >
              <Stepper.Minus data-action="step-agents-at-once" data-step="-1" aria-label="Fewer agents" />
              <Stepper.Value name="agentsAtOnce" data-part="agents-at-once" />
              <Stepper.Plus data-action="step-agents-at-once" data-step="1" aria-label="More agents" />
            </Stepper>
            <Segmented
              label="New Items"
              look="joined"
              value={shown.newItems}
              options={NEW_ITEMS_OPTIONS}
              onValueChange={(newItems) => void change(shown, { newItems }, "New Items")}
              data-part="new-items"
            />
            <Pane.Actions>
              <Button ref={closeFocus} data-action="close-batch" data-batch={shown.id} disabled={!writable || shown.closing || lock.has(shown.id)} onClick={() => close(shown)}>
                {shown.closing ? "Closing…" : "Close the batch"}
              </Button>
            </Pane.Actions>
          </Pane>
        ) : null}
      </Stack>
      <ConfirmDialog
        open={asking !== null}
        title={`Close ${asking?.name ?? "the batch"}?`}
        detail={asking === null ? "" : (closeWords(asking.leaving, dropQuestions) ?? "")}
        confirmLabel="Close the batch"
        onConfirm={() => {
          const entry = asking;
          setAsking(null);
          if (entry !== null) {
            void change(entry, dropQuestions ? { close: true, dropQuestions } : { close: true }, "Close the batch");
          }
        }}
        onCancel={() => setAsking(null)}
        returnFocus={closeFocus}
        data-part="close-batch-dialog"
      >
        {asking !== null && asking.leaving.waiting + asking.leaving.blocked > 0 ? (
          <Switch
            checked={dropQuestions}
            label="Drop their open Questions"
            detail="The Items that did not start stay in the closed batch"
            onCheckedChange={setDropQuestions}
            data-action="drop-questions"
          />
        ) : null}
      </ConfirmDialog>
      <ConfirmDialog
        open={removing !== null}
        tone="danger"
        title={`Remove ${removing?.name ?? "the batch"}?`}
        detail={removing === null ? "" : removeWords(removing)}
        confirmLabel="Remove"
        onConfirm={() => {
          const entry = removing;
          setRemoving(null);
          if (entry !== null) {
            void change(entry, { remove: true }, "Remove the batch");
          }
        }}
        onCancel={() => setRemoving(null)}
        returnFocus={removeFocus}
        data-part="remove-batch-dialog"
      />
    </section>
  );
}
