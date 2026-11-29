import { useEffect, useRef, useState } from "react";
import { APPLY_FIRST, changeLines, differencesWords, EXPORT_ONLY, FILE_PATH, leftOutWords, runsNewWords, SAVE_WHAT, savedWords } from "../../model/flowFile";
import type { FlowId } from "../../protocol/generated/FlowId";
import type { FlowLayer } from "../../protocol/generated/FlowLayer";
import type { FlowsImport } from "../../protocol/generated/FlowsImport";
import type { FlowsSaved } from "../../protocol/generated/FlowsSaved";
import { errorText } from "../send";
import { Button } from "../ui/Button";
import { DiffLines } from "../ui/DiffLines";
import { LineList } from "../ui/LineList";
import { Pane } from "../ui/Pane";
import { ReadOnlyBlock } from "../ui/ReadOnlyBlock";
import { Cluster } from "../ui/Stack";
import { TextArea } from "../ui/TextArea";
import { TextLink } from "../ui/TextLink";
import type { FlowReads, Read } from "./flowReads";
import { FlowToolPage, ReadNote } from "./FlowToolPage";
import { useFlowRead, type ReadState } from "./useFlowRead";

/** The flow file's text as a file the HUD made (`flows.json`). */
function fileUrl(text: string): string {
  return URL.createObjectURL(new Blob([text], { type: "application/json" }));
}

export type FlowExportProps = {
  reads: FlowReads;
  onClose(): void;
};

/**
 * Export (D23, board 3.8): the repository's flows and label rules as the flow file's text (`flows.export`), in a block
 * read as it is, with Copy and Save (`flows.json`, a `blob:` URL the desktop shell saves). Step 2, a permission and an allow list never go in a file (D18).
 */
export function FlowExport({ reads, onClose }: FlowExportProps) {
  // Save's file is a `blob:` URL the HUD makes when the text comes: the desktop shell saves only the HUD's own files.
  const read = useFlowRead(() => reads.exportText(null).then((answer): Read<{ text: string; url: string }> => (answer.ok ? { ok: true, result: { text: answer.result.text, url: fileUrl(answer.result.text) } } : answer)));
  const [copied, setCopied] = useState<string | null>(null);
  const text = read.state === "read" ? read.result.text : "";
  const saved = read.state === "read" ? read.result.url : undefined;
  useEffect(
    () => () => {
      if (saved !== undefined) {
        URL.revokeObjectURL(saved);
      }
    },
    [saved],
  );
  return (
    <FlowToolPage name="Export" flow={null} head={`Export · ${FILE_PATH} · every flow and label rule`} onClose={onClose}>
      {read.state !== "read" ? (
        <ReadNote read={read} what="the flows" />
      ) : (
        <>
          <ReadOnlyBlock look="text" text={text} data-part="export-text" />
          <Cluster>
            <Button
              data-action="copy-file"
              onClick={() =>
                navigator.clipboard.writeText(text).then(
                  () => setCopied("Copied."),
                  (error: unknown) => setCopied(`Not copied: ${errorText(error)}`),
                )
              }
            >
              Copy
            </Button>
            <TextLink.Download look="button" href={saved} name="flows.json" data-action="save-file">
              Save
            </TextLink.Download>
          </Cluster>
          {copied === null ? null : (
            <Pane.Note tone="muted" role="status" data-part="copied">
              {copied}
            </Pane.Note>
          )}
        </>
      )}
    </FlowToolPage>
  );
}

export type FlowImportProps = {
  reads: FlowReads;
  names(flow: FlowId): string;
  /** Stages the layer the engine answered for Apply (a `flows` doc with `imported`). */
  onStage(layer: FlowLayer): void;
  onClose(): void;
};

/**
 * Import (D23, board 3.8, Ruling R9): a flow file pasted in, read by the engine (`flows.import`), which answers the line
 * that does not read and why, or what the file would change from the flows now (over every layer), each command and
 * text it would run new, in mono, and each flow it left out (Rulings R32, R36), all before anything is staged (spec
 * §9.5). Stage the import puts the engine's layer in the draft: Apply sends it as the repository's flows (`imported`);
 * an Import never removes a local flow, and the full prompts set here stay where the file sets none.
 */
export function FlowImport({ reads, names, onStage, onClose }: FlowImportProps) {
  const [text, setText] = useState("");
  const [read, setRead] = useState<ReadState<FlowsImport> | null>(null);
  const [staged, setStaged] = useState(false);
  // Each read is numbered: an answer to an older text, or one that came after an edit, is not shown.
  const asked = useRef(0);
  const answer = read?.state === "read" ? read.result : null;
  const change = answer !== null && "changes" in answer ? answer : null;
  const lines = change === null ? [] : changeLines(change.changes, names);
  const readFile = () => {
    asked.current += 1;
    const mine = asked.current;
    setRead({ state: "reading" });
    void reads.importFile(text).then((reply) => {
      if (asked.current === mine) {
        setRead(reply.ok ? { state: "read", result: reply.result } : { state: "failed", why: reply.why });
      }
    });
  };
  return (
    <FlowToolPage name="Import" flow={null} head={`Import · ${FILE_PATH} · it waits for Apply`} onClose={onClose}>
      <TextArea
        look="page"
        label="The flow file"
        rows={10}
        spellCheck={false}
        value={text}
        onChange={(event) => {
          setText(event.target.value);
          asked.current += 1;
          setRead(null);
          setStaged(false);
        }}
      />
      <Cluster>
        <Button data-action="read-file" disabled={text.trim() === "" || read?.state === "reading"} onClick={readFile}>
          Read the file
        </Button>
      </Cluster>
      {read === null ? null : read.state !== "read" ? (
        <ReadNote read={read} what="the file" />
      ) : change === null ? (
        <Pane.Note tone="danger" role="status" data-part="import-refused">
          {"line" in read.result ? `Line ${read.result.line}: ${read.result.why}` : ""}
        </Pane.Note>
      ) : (
        <>
          <DiffLines label={differencesWords(lines.length)} lines={lines} empty="No difference from your flows." data-part="import-lines" />
          {change.newCommands.length === 0 ? null : <LineList label={runsNewWords(change.newCommands)} lines={change.newCommands} data-part="new-commands" />}
          {change.leftOut.length === 0 ? null : <LineList label={leftOutWords(change.leftOut.length)} lines={change.leftOut} data-part="left-out" />}
          <Cluster>
            <Button
              variant="primary"
              data-action="stage-import"
              disabled={staged || change.layer === undefined}
              onClick={() => {
                if (change.layer !== undefined) {
                  onStage(change.layer);
                  setStaged(true);
                }
              }}
            >
              Stage the import
            </Button>
          </Cluster>
          {staged ? (
            <Pane.Note tone="attention" role="status" data-part="import-staged">
              Staged: Apply sends it as this repository's flows. Your other flows, step 2 and the full prompts set here stay where the file sets none.
            </Pane.Note>
          ) : null}
        </>
      )}
    </FlowToolPage>
  );
}

export type FlowSaveProps = {
  reads: FlowReads;
  /** Whether flow values of this repository are staged: Save writes the flows in use, so it waits for Apply. */
  staged: boolean;
  /** A key of the flows Save would write (the repository's newest taken `flows` doc, its flow file): a change reads them again. */
  flowsNow: string;
  /** Opens Export, the way where Save cannot write (Ruling R35's "Export only on this machine"). */
  onExport(): void;
  onClose(): void;
};

/**
 * Save to the repository (D19, board 3.6's link; Ruling R35), a page as the other tools are: first what it writes, the
 * flow file's text (`flows.export`, the flows in use, read again on each new version and after an Apply) and where (a new branch `jarvis/flows-<its commit>`, a PR onto the
 * default branch, with the user's git credentials); while flow changes are staged, a gold "Apply first" line and its
 * button off. Its one button sends `flows.save`; the answer takes the button's place: the PR and its link, under the
 * write guard nothing written and its "would …" lines, else the engine's reason ("Export only on this machine" offers
 * Export).
 */
export function FlowSave({ reads, staged, flowsNow, onExport, onClose }: FlowSaveProps) {
  // Read again whenever what Save would write can change (an Apply, a new version): the button waits for that read.
  const file = useFlowRead(() => reads.exportText(null), `${flowsNow}|${staged ? "staged" : "applied"}`);
  const [saved, setSaved] = useState<ReadState<FlowsSaved> | null>(null);
  const save = () => {
    setSaved({ state: "reading" });
    void reads.save().then((reply) => setSaved(reply.ok ? { state: "read", result: reply.result } : { state: "failed", why: reply.why }));
  };
  return (
    <FlowToolPage name="Save to the repository" flow={null} head={`Save · ${FILE_PATH} · a new branch and a PR`} onClose={onClose}>
      {file.state !== "read" ? <ReadNote read={file} what="the flows" /> : <ReadOnlyBlock look="text" text={file.result.text} data-part="export-text" />}
      <Pane.Note tone="muted" data-part="save-what">
        {SAVE_WHAT}
      </Pane.Note>
      {saved === null ? (
        <>
          {staged ? (
            <Pane.Note tone="attention" role="status" data-part="apply-first">
              {APPLY_FIRST}
            </Pane.Note>
          ) : null}
          <Cluster>
            <Button variant="primary" data-action="send-save" disabled={staged || file.state !== "read"} onClick={save}>
              Save to the repository
            </Button>
          </Cluster>
        </>
      ) : saved.state === "reading" ? (
        <Pane.Note tone="muted" role="status" data-part="tool-reading">
          Saving the flows to the repository…
        </Pane.Note>
      ) : saved.state === "failed" ? (
        <>
          <Pane.Note tone="danger" role="status" data-part="save-refused">
            {`Not saved: ${saved.why}`}
          </Pane.Note>
          {saved.why === EXPORT_ONLY ? (
            <Cluster>
              <Button data-action="open-export" onClick={onExport}>
                Open Export
              </Button>
            </Cluster>
          ) : null}
        </>
      ) : (
        <>
          <Pane.Note tone={saved.result.number === null ? "attention" : "muted"} role="status" data-part="save-answer">
            {savedWords(saved.result)}
          </Pane.Note>
          {saved.result.url === null || saved.result.number === null ? null : (
            <Cluster>
              <TextLink href={saved.result.url}>{`Open PR #${saved.result.number}`}</TextLink>
            </Cluster>
          )}
          {saved.result.held.length === 0 ? null : <LineList label="The write guard held" lines={saved.result.held} data-part="save-held" />}
        </>
      )}
    </FlowToolPage>
  );
}
