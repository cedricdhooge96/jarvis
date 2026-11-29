import { useState } from "react";
import { needsYouLine } from "../../model/flowFile";
import { isBuiltInKey } from "../../model/flowLayers";
import type { FlowPreview as Preview } from "../../protocol/generated/FlowPreview";
import type { FlowView } from "../../protocol/generated/FlowView";
import type { Verdict } from "../../protocol/generated/Verdict";
import { Button } from "../ui/Button";
import { Pane } from "../ui/Pane";
import { Cluster, Stack } from "../ui/Stack";
import { TextField } from "../ui/TextField";
import { VerdictRows } from "../ui/VerdictRows";
import type { FlowReads } from "./flowReads";
import { FlowToolPage, ReadNote } from "./FlowToolPage";
import type { ReadState } from "./useFlowRead";

export type FlowPreviewProps = {
  flow: FlowView;
  reads: FlowReads;
  onClose(): void;
};

/** A row's reason: what the user does, why it is skipped, or what it depends on (D22: "depends on the rating: …"). */
function whyOf(verdict: Verdict): string {
  switch (verdict.kind) {
    case "runs":
      return "";
    case "dependsOn":
      return `depends on ${verdict.why}`;
    default:
      return verdict.why;
  }
}

/**
 * Preview on an issue (board 3.7, D22): the user names an issue of the repository (`#102`, `acme/demo#102`, its link),
 * and the engine walks the flow on it with `flow.preview`, running and rating nothing. A row per step: `Will run` cyan,
 * `Will ask you` gold with what the user does, `Skipped` neutral with why, `Depends` (a fact not read yet) with what
 * it depends on; own steps in violet. The last line counts the moments that need the user, in gold.
 */
export function FlowPreview({ flow, reads, onClose }: FlowPreviewProps) {
  const [ref, setRef] = useState("");
  const [asked, setAsked] = useState<string | null>(null);
  const [read, setRead] = useState<ReadState<Preview> | null>(null);

  async function preview() {
    const named = ref.trim();
    if (named === "") {
      return;
    }
    setAsked(named);
    setRead({ state: "reading" });
    const answer = await reads.preview(flow.id, named);
    setRead(answer.ok ? { state: "read", result: answer.result } : { state: "failed", why: answer.why });
  }

  return (
    <FlowToolPage name="Preview on an issue" flow={flow.name} onClose={onClose}>
      <Cluster>
        <TextField
          look="line"
          label="Issue"
          placeholder="#102, owner/repo#102 or its link"
          value={ref}
          onChange={(event) => setRef(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") {
              void preview();
            }
          }}
        />
        <Button variant="primary" data-action="preview-flow" disabled={ref.trim() === ""} onClick={() => void preview()}>
          Preview
        </Button>
      </Cluster>
      <Pane.Note tone="muted">Jarvis walks the flow on the issue. Nothing runs and nothing is rated.</Pane.Note>
      {read === null ? null : read.state === "read" ? (
        <Pane as="div" data-part="flow-preview">
          <Stack gap="normal">
            <Pane.Head data-part="preview-head" label="Preview · nothing runs" aside={`flow: ${flow.name}`} />
            <Pane.Title>{read.result.title}</Pane.Title>
            <VerdictRows label={`${flow.name} on ${asked ?? ""}`}>
              {read.result.rows.map((row) => (
                <VerdictRows.Row key={row.key} data-step={row.key} number={row.number} name={row.name} own={!isBuiltInKey(row.key)} verdict={row.verdict.kind} why={whyOf(row.verdict)} />
              ))}
            </VerdictRows>
            <Pane.Note tone="attention" data-part="needs-you">
              {needsYouLine(read.result.needsYou)}
            </Pane.Note>
          </Stack>
        </Pane>
      ) : (
        <ReadNote read={read} what="the issue" />
      )}
    </FlowToolPage>
  );
}
