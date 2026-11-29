import { changeLines, fromDefaultWords } from "../../model/flowFile";
import type { FlowId } from "../../protocol/generated/FlowId";
import type { FlowView } from "../../protocol/generated/FlowView";
import { DiffLines } from "../ui/DiffLines";
import type { FlowReads } from "./flowReads";
import { FlowToolPage, ReadNote } from "./FlowToolPage";
import { useFlowRead } from "./useFlowRead";

export type FlowCompareProps = {
  flow: FlowView;
  reads: FlowReads;
  /** A flow's name by its id. */
  names(flow: FlowId): string;
  onClose(): void;
};

/**
 * Compare with default (D23: board 3.7's panel with board 3.8's lines): each value of the flow, as it applies now, that
 * differs from its built-in flow (`flows.compare`), one line each (`~` changed, `+` an own step added).
 */
export function FlowCompare({ flow, reads, names, onClose }: FlowCompareProps) {
  const read = useFlowRead(() => reads.compare(flow.id));
  const lines = read.state === "read" ? changeLines(read.result, names) : [];
  return (
    <FlowToolPage name="Compare with default" flow={flow.name} head={`Compare with default · flow: ${flow.name}`} onClose={onClose}>
      {read.state === "read" ? <DiffLines label={fromDefaultWords(lines.length)} lines={lines} empty="No change from the default." data-part="compare-lines" /> : <ReadNote read={read} what="the flow" />}
    </FlowToolPage>
  );
}
