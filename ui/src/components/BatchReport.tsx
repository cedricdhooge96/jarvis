import { useId, useState } from "react";
import { useWide } from "../hooks/useWide";
import { BY_HAND_NOTHING, reportText, type ReportView } from "../model/batchReport";
import type { ItemId } from "../protocol/generated/ItemId";
import { errorText } from "./send";
import { Button } from "./ui/Button";
import { ChipToggle } from "./ui/ChipToggle";
import { FactList } from "./ui/FactList";
import { MonoChip } from "./ui/MonoChip";
import { Report } from "./ui/Report";
import { Cluster } from "./ui/Stack";
import { TextLink } from "./ui/TextLink";

export type BatchReportProps = {
  view: ReportView;
  /** The id of the report's region, which its batch chip opens and folds. */
  id: string;
  /** The HUD can write: Close the batch and Retry act. */
  writable: boolean;
  /** A close of this batch is on its way, or not taken yet. */
  closing: boolean;
  /** Whether a Retry of `item` is on its way, or not taken yet. */
  retrying(item: ItemId): boolean;
  onRetry(item: ItemId): void;
  onClose(): void;
  /** Puts the text on the clipboard (`navigator.clipboard.writeText` in the HUD). */
  copy(text: string): Promise<void>;
};

/**
 * A batch's report (board 6.3, D9 P3-F A): a card in the right column under the Batches list, edged green. Its head
 * (`BATCH epic #40 · DONE`, or `ALL DONE FOR NOW`) and how long it ran, the three counts, the user's decisions, the
 * agents and the usage peaks, one row per Item with its PR, what it came to and, blocked, why with a Retry (board 6.3's
 * FAILS), or, with no Item, "Nothing to do" (final review M5), the steps a person did by hand (issue #154, "Done by hand":
 * one row per step with its Copy as RCA row; not on the board, drawn as the Items' rows), what was left behind, then Copy
 * as text and Close the batch.
 */
export function BatchReport({ view, id, writable, closing, retrying, onRetry, onClose, copy }: BatchReportProps) {
  const [copied, setCopied] = useState<"copied" | { failed: string } | null>(null);
  // P3-F A, "the queue stays in view": the Item rows fold behind their toggle on a desktop, and show on a phone, whose
  // page scrolls; the head, the counts, the facts and the buttons always show.
  const wide = useWide();
  const [rowsOpen, setRowsOpen] = useState<boolean | null>(null);
  const rowsShown = rowsOpen ?? !wide;
  const rowsId = useId();
  // Issue #154: the steps a person did by hand are what the person must write a root cause for, so they show open.
  const [handOpen, setHandOpen] = useState(true);
  const handId = useId();

  function copyWords(text: string) {
    copy(text).then(
      () => setCopied("copied"),
      (error: unknown) => setCopied({ failed: errorText(error) }),
    );
  }

  return (
    <Report id={id} data-part="batch-report" data-batch={view.batch}>
      <Report.Head title={view.title} time={view.took} />
      <Report.Tallies>
        {view.tallies.map((tally) => (
          <Report.Tally key={tally.word} {...tally} />
        ))}
      </Report.Tallies>
      <FactList look="rows" data-part="report-facts">
        <FactList.Item term="You">{view.you}</FactList.Item>
        <FactList.Item term="Agents">{view.agents}</FactList.Item>
        {view.usage === null ? null : <FactList.Item term="Usage">{view.usage}</FactList.Item>}
        {view.tokens === null ? null : <FactList.Item term="Tokens">{view.tokens}</FactList.Item>}
      </FactList>
      {/* Final review M5: a source with no Item of its own ends at once; its report says so, with no rows to fold. */}
      {view.nothing !== null ? (
        <Report.Note tone="idle" data-part="nothing-to-do">
          {view.nothing}
        </Report.Note>
      ) : (
        <>
          <Cluster>
            <ChipToggle tone="live" label={`Items (${view.rows.length})`} expanded={rowsShown} controls={rowsId} data-action="report-rows" onToggle={() => setRowsOpen(!rowsShown)} />
            {view.byHand.length === 0 ? null : (
              <ChipToggle tone="live" label={`Done by hand (${view.byHand.length})`} expanded={handOpen} controls={handId} data-action="report-by-hand" onToggle={() => setHandOpen(!handOpen)} />
            )}
          </Cluster>
          <Report.Rows label="Each Item" id={rowsId} hidden={!rowsShown}>
            {view.rows.map((row) => (
              <Report.Row
                key={row.item}
                data-item={row.item}
                name={row.name}
                title={row.title}
                link={row.pr === null ? "—" : <TextLink href={row.pr.url}>{row.pr.label}</TextLink>}
                outcome={<MonoChip.Outcome outcome={row.outcome} />}
              >
                {row.outcome === "blocked" ? (
                  <Report.Reason
                    action={
                      <Button data-action="command" data-type="retry" data-item={row.item} disabled={!writable || retrying(row.item)} onClick={() => onRetry(row.item)}>
                        {retrying(row.item) ? "Retry queued" : "Retry"}
                      </Button>
                    }
                  >
                    {row.reason ?? "Blocked."}
                  </Report.Reason>
                ) : row.outcome === "noPr" ? (
                  <Report.Writes why={row.reason} writes={row.writes} />
                ) : null}
                {row.ranOn === null ? null : <Report.Cell ranOn={row.ranOn} limit={row.aboveLimit ? "above" : "within"} />}
                {row.tokens === null ? null : <Report.Tokens>{row.tokens}</Report.Tokens>}
              </Report.Row>
            ))}
          </Report.Rows>
          {view.byHand.length === 0 ? null : (
            <Report.Rows label="Done by hand" id={handId} hidden={!handOpen}>
              {view.byHand.map((step) => (
                <Report.Hand
                  key={`${step.item}-${step.when}-${step.what}`}
                  data-item={step.item}
                  name={step.name}
                  what={step.what}
                  when={step.when}
                  action={
                    <Button data-action="copy-rca-row" data-item={step.item} aria-label={`Copy as RCA row of ${step.name}`} onClick={() => copyWords(step.rca)}>
                      Copy as RCA row
                    </Button>
                  }
                />
              ))}
            </Report.Rows>
          )}
        </>
      )}
      {view.byHand.length === 0 ? (
        <Report.Note tone="success" data-part="by-hand-nothing">
          {BY_HAND_NOTHING}
        </Report.Note>
      ) : null}
      <Report.Note tone={view.leftBehind.tone} data-part="left-behind">
        {view.leftBehind.text}
      </Report.Note>
      {copied === null ? null : (
        <Report.Note tone={copied === "copied" ? "success" : "danger"} role="status" data-part="copied">
          {copied === "copied" ? "Copied." : `Not copied: ${copied.failed}`}
        </Report.Note>
      )}
      <Report.Actions>
        <Button data-action="copy-report" onClick={() => copyWords(reportText(view))}>
          Copy as text
        </Button>
        <Button variant="primary" data-action="close-batch" data-batch={view.batch} disabled={!writable || closing} onClick={onClose}>
          {closing ? "Closing…" : "Close the batch"}
        </Button>
      </Report.Actions>
    </Report>
  );
}
