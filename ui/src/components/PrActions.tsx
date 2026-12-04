import { canMerge, prReadLine } from "../model/prActions";
import type { StoredItem } from "../model/types";
import type { CommandType } from "../protocol/generated/CommandType";
import { Button } from "./ui/Button";
import { Pane } from "./ui/Pane";

export type PrActionsProps = {
  item: Pick<StoredItem, "id" | "class" | "pr" | "prRead">;
  /** The clock at the snapshot, for the read's time. */
  now: number;
  /** Whether the HUD can write to Jarvis. */
  writable: boolean;
  /** Whether a command of a type for this Item is on its way or not taken yet: its button says it is queued. */
  isQueued(type: CommandType): boolean;
  onCommand(type: CommandType): void;
  /** The note Jarvis took the Item's newest command with ("not merged: …"), while it speaks for the Item. */
  note?: string | null;
};

/**
 * A PR Item's actions (issue #128): the newest read of its PR (its time, and GitHub's words when it failed), Read the PR
 * again, and Merge while GitHub reads the PR approved with no conflict and its checks passed. Both are actions the
 * engine takes at once; Merge is not the MERGE? card, which stays where it is.
 */
export function PrActions({ item, now, writable, isQueued, onCommand, note = null }: PrActionsProps) {
  if (!item.pr) {
    return null;
  }
  const read = prReadLine(item.prRead, now);
  const merges = canMerge(item);
  return (
    <>
      <Pane.Note tone={read.failed ? "danger" : "muted"} data-part="pr-read" role={read.failed ? "status" : undefined}>
        {read.text}
      </Pane.Note>
      <Pane.Actions data-part="pr-actions">
        <Button variant="secondary" size="compact" data-action="command" data-type="readPr" data-item={item.id} disabled={isQueued("readPr") || !writable} onClick={() => onCommand("readPr")}>
          {isQueued("readPr") ? "Reading the PR" : "Read the PR again"}
        </Button>
        {merges ? (
          <Button variant="attention-primary" size="compact" data-action="command" data-type="mergePr" data-item={item.id} disabled={isQueued("mergePr") || !writable} onClick={() => onCommand("mergePr")}>
            {isQueued("mergePr") ? "Merge queued" : `Merge #${item.pr.number}`}
          </Button>
        ) : null}
      </Pane.Actions>
      {note ? (
        <Pane.Note tone="attention" role="status" data-part="pr-command-note">
          {note}
        </Pane.Note>
      ) : null}
    </>
  );
}
