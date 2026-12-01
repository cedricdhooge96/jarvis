import { useRef, useState } from "react";
import type { BatchChange } from "../hooks/useBatchChange";
import { closeWords, NEW_ITEMS_OPTIONS, removeWords, type BatchEntry } from "../model/batchMenu";
import type { BatchId } from "../protocol/generated/BatchId";
import { Button } from "./ui/Button";
import { ConfirmDialog } from "./ui/ConfirmDialog";
import { Pane } from "./ui/Pane";
import { Segmented } from "./ui/Segmented";
import { Switch } from "./ui/Switch";

export type BatchMenuProps = {
  entry: BatchEntry;
  /** The menu's id: its cog's (or its chip's) `aria-controls`. */
  id: string;
  writable: boolean;
  /** The batch's changes, shared with its report (`useBatchChange`). */
  changes: BatchChange;
  /** Opens the batch's report: a done batch's Open the report, a growing batch's Close while it is all done for now. */
  onReport(batch: BatchId): void;
};

/**
 * One batch's own menu (board 4.3's "later the batch's own menu", Ruling R19), opened from the cog on its chip over the
 * hive (issue #35): the rule for new Items and Close, each one `batchSettings` doc that acts at once. A batch has no
 * agents at once of its own (issue #35): the machine's is the one limit (Settings › Limits and usage). A done batch
 * takes only its close (the engine's), so its menu offers its report and Close; a growing batch all done for now shows
 * its report on Close, whose Close the batch closes it. Close asks first while Items are not done (Ruling R16: they go
 * on as loose work), says what stops and what goes on, and offers to drop the open Questions of the Items that did not
 * start (issue #14). A closed batch's menu (in the right column, from its chip there) has its one action, Remove, which
 * asks first. A remote tab has the same controls (the engine's gate takes a `batchSettings` doc from a paired browser).
 */
export function BatchMenu({ entry, id, writable, changes, onReport }: BatchMenuProps) {
  const [asking, setAsking] = useState(false);
  // Issue #14: whether the close asked drops the open Questions of the Items that did not start.
  const [dropQuestions, setDropQuestions] = useState(false);
  const [removing, setRemoving] = useState(false);
  const closeFocus = useRef<HTMLButtonElement>(null);
  const removeFocus = useRef<HTMLButtonElement>(null);
  const locked = !writable || changes.busy(entry.id);

  /** Close: a growing batch all done for now shows its report first; Items not done ask first. */
  function close() {
    if (entry.report === "on-close") {
      onReport(entry.id);
      return;
    }
    if (closeWords(entry.leaving, false) !== null) {
      setDropQuestions(false);
      setAsking(true);
      return;
    }
    void changes.change(entry.id, { close: true }, "Close the batch");
  }

  if (entry.word === "closed") {
    return (
      <Pane as="div" id={id} data-part="batch-menu" data-batch={entry.id}>
        <Pane.Label>{entry.name} · closed</Pane.Label>
        <Pane.Actions>
          <Button ref={removeFocus} data-action="remove-batch" data-batch={entry.id} disabled={locked || entry.removing} onClick={() => setRemoving(true)}>
            {entry.removing ? "Removing…" : "Remove the batch"}
          </Button>
        </Pane.Actions>
        <ConfirmDialog
          open={removing}
          tone="danger"
          title={`Remove ${entry.name}?`}
          detail={removeWords(entry)}
          confirmLabel="Remove"
          onConfirm={() => {
            setRemoving(false);
            void changes.change(entry.id, { remove: true }, "Remove the batch");
          }}
          onCancel={() => setRemoving(false)}
          returnFocus={removeFocus}
          data-part="remove-batch-dialog"
        />
      </Pane>
    );
  }

  return (
    <Pane as="div" id={id} data-part="batch-menu" data-batch={entry.id}>
      <Pane.Label>
        {entry.name}
        {entry.word === null ? "" : ` · ${entry.word}`}
      </Pane.Label>
      {/* A done batch takes only its close (the engine's `BATCH_IS_DONE`): its rule for new Items is past. */}
      {entry.word === "done" ? null : (
        <Segmented
          label="New Items"
          look="joined"
          value={entry.newItems}
          options={NEW_ITEMS_OPTIONS}
          onValueChange={(newItems) => void changes.change(entry.id, { newItems }, "New Items")}
          data-part="new-items"
        />
      )}
      <Pane.Actions>
        {entry.report === "shown" ? (
          <Button variant="dim" data-action="open-report" data-batch={entry.id} onClick={() => onReport(entry.id)}>
            Open the report
          </Button>
        ) : null}
        <Button ref={closeFocus} data-action="close-batch" data-batch={entry.id} disabled={locked || entry.closing} onClick={close}>
          {entry.closing ? "Closing…" : "Close the batch"}
        </Button>
      </Pane.Actions>
      <ConfirmDialog
        open={asking}
        title={`Close ${entry.name}?`}
        detail={closeWords(entry.leaving, dropQuestions) ?? ""}
        confirmLabel="Close the batch"
        onConfirm={() => {
          setAsking(false);
          void changes.change(entry.id, dropQuestions ? { close: true, dropQuestions } : { close: true }, "Close the batch");
        }}
        onCancel={() => setAsking(false)}
        returnFocus={closeFocus}
        data-part="close-batch-dialog"
      >
        {entry.leaving.waiting + entry.leaving.blocked > 0 ? (
          <Switch
            checked={dropQuestions}
            label="Drop their open Questions"
            detail="The Items that did not start stay in the closed batch"
            onCheckedChange={setDropQuestions}
            data-action="drop-questions"
          />
        ) : null}
      </ConfirmDialog>
    </Pane>
  );
}
