import { useRef, useState } from "react";
import { changeLines, fromNowWords, RESTORE_ALONE, runsNewWords } from "../../model/flowFile";
import { clockTime } from "../../model/time";
import type { FlowId } from "../../protocol/generated/FlowId";
import type { FlowsChange } from "../../protocol/generated/FlowsChange";
import type { FlowVersion } from "../../protocol/generated/FlowVersion";
import { Button } from "../ui/Button";
import { DiffLines } from "../ui/DiffLines";
import { Label } from "../ui/Label";
import { LineList } from "../ui/LineList";
import { MonoChip } from "../ui/MonoChip";
import { Pane } from "../ui/Pane";
import { Cluster, Stack } from "../ui/Stack";
import type { FlowReads } from "./flowReads";
import { FlowToolPage, ReadNote } from "./FlowToolPage";
import { useFlowRead, type ReadState } from "./useFlowRead";

export type FlowHistoryProps = {
  reads: FlowReads;
  names(flow: FlowId): string;
  /** Restore (D1, Ruling R9): stages the version's `restores` mark for Apply, after the engine's diff from now; none on a remote tab (D17). */
  onRestore: ((version: FlowVersion) => void) | null;
  /** The version Restore staged, which says so. */
  staged: string | null;
  /** Whether other flow values of the repository are staged: a restore goes alone, so Stage the restore says so. */
  othersStaged: boolean;
  onClose(): void;
};

/** A version's date and time as its row names it: "18 Nov 09:30". */
function whenOf(at: string): string {
  const date = new Date(at);
  return `${date.toLocaleDateString("en-GB", { day: "numeric", month: "short" })} ${clockTime(at)}`;
}

/**
 * History (D1, D23: board 3.7's rows with board 3.8's lines): each saved version of the repository's flows
 * (`flows.history`), newest first, when Jarvis took it and from where, and its changes against the version before it.
 * The newest is the flows now. Restore asks the engine what that version would change from now (`flows.restore`, Ruling
 * R9: each flow it would drop, each command and text it would bring back) and shows it before the Yes; Stage the
 * restore then stages the version's mark for Apply, and the engine takes that version's whole layer, prompts included.
 */
export function FlowHistory({ reads, names, onRestore, staged, othersStaged, onClose }: FlowHistoryProps) {
  const read = useFlowRead(() => reads.history());
  // The version whose Restore was asked, and the engine's diff from now; a newer ask replaces an older one's answer.
  const [restoring, setRestoring] = useState<{ doc: string; read: ReadState<FlowsChange> } | null>(null);
  const asked = useRef(0);
  const askRestore = (version: FlowVersion) => {
    asked.current += 1;
    const mine = asked.current;
    setRestoring({ doc: version.doc, read: { state: "reading" } });
    void reads.restore(version.doc).then((reply) => {
      if (asked.current === mine) {
        setRestoring({ doc: version.doc, read: reply.ok ? { state: "read", result: reply.result } : { state: "failed", why: reply.why } });
      }
    });
  };
  return (
    <FlowToolPage name="History" flow={null} head="History · every flow · newest first" onClose={onClose}>
      {read.state !== "read" ? (
        <ReadNote read={read} what="the history" />
      ) : read.result.length === 0 ? (
        <Pane.Note tone="muted" data-part="history-empty">
          No saved version yet: each Apply of the flows saves one.
        </Pane.Note>
      ) : (
        <Stack gap="loose">
          {read.result.map((version, index) => {
            const lines = changeLines(version.changes, names);
            return (
              <Stack key={version.doc} gap="tight" data-part="version" data-doc={version.doc}>
                <Cluster>
                  <Label tone="plain">{`${whenOf(version.at)} · ${version.by}`}</Label>
                  {index === 0 ? <MonoChip.Here data-part="version-now">Now</MonoChip.Here> : null}
                  {index > 0 && onRestore !== null ? (
                    <Button variant="link" data-action="restore-version" aria-expanded={restoring?.doc === version.doc} onClick={() => askRestore(version)}>
                      Restore this version
                    </Button>
                  ) : null}
                </Cluster>
                <DiffLines label={`Changes of ${whenOf(version.at)}`} lines={lines} empty="No change: the same flows as before." />
                {restoring?.doc === version.doc && onRestore !== null ? <RestorePreview read={restoring.read} names={names} onStage={() => onRestore(version)} staged={staged === version.doc} othersStaged={othersStaged} /> : null}
                {staged === version.doc ? (
                  <Pane.Note tone="attention" role="status" data-part="restore-staged">
                    Restore staged: Apply sends it, and Jarvis takes this version whole, its full prompts too.
                  </Pane.Note>
                ) : null}
              </Stack>
            );
          })}
        </Stack>
      )}
    </FlowToolPage>
  );
}

type RestorePreviewProps = {
  read: ReadState<FlowsChange>;
  names(flow: FlowId): string;
  onStage(): void;
  /** Whether this version's restore is staged now. */
  staged: boolean;
  othersStaged: boolean;
};

/**
 * What a Restore would change from now, as the engine answers it: board 3.8's evidence line ("Restore · 2 differences
 * from now") over its lines, so the list Stage the restore takes is plain, each new command in mono, then Stage the
 * restore, and beside it, while other flow values are staged, that a restore goes alone.
 */
function RestorePreview({ read, names, onStage, staged, othersStaged }: RestorePreviewProps) {
  if (read.state !== "read") {
    return <ReadNote read={read} what="what it would change" />;
  }
  const lines = changeLines(read.result.changes, names);
  return (
    <Stack gap="tight" data-part="restore-preview">
      <Pane.Note tone="muted" data-part="restore-caption">{`Restore · ${fromNowWords(lines.length)}`}</Pane.Note>
      <DiffLines label={fromNowWords(lines.length)} lines={lines} empty="No difference from now." data-part="restore-lines" />
      {read.result.newCommands.length === 0 ? null : <LineList label={runsNewWords(read.result.newCommands)} lines={read.result.newCommands} data-part="new-commands" />}
      <Cluster>
        <Button variant="primary" data-action="stage-restore" disabled={staged} onClick={onStage}>
          Stage the restore
        </Button>
      </Cluster>
      {othersStaged ? (
        <Pane.Note tone="attention" role="status" data-part="restore-alone">
          {RESTORE_ALONE}
        </Pane.Note>
      ) : null}
    </Stack>
  );
}
