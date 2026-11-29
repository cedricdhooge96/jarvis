import type { ReactNode } from "react";
import { Button } from "../ui/Button";
import { Label } from "../ui/Label";
import { Pane } from "../ui/Pane";
import { PanelHeading } from "../ui/PanelHeading";
import { Cluster, Stack } from "../ui/Stack";
import type { ReadState } from "./useFlowRead";

export type FlowToolPageProps = {
  /** The tool's name: "Preview on an issue". */
  name: string;
  /** The flow it reads, named in the lead ("Feature"); none for the repository's every flow. */
  flow: string | null;
  /** Its panel's head line (board 3.7's `.top`): "Compare with default · flow: Feature". */
  head?: string;
  onClose(): void;
  children: ReactNode;
};

/**
 * A page of the Flows tab's tools (user-flow P4 Task 15; D23: board 3.7's panel), in place of the step list as the
 * full prompt's: its heading and Close, its head line in the accent's mono capitals, then its body.
 */
export function FlowToolPage({ name, flow, head, onClose, children }: FlowToolPageProps) {
  return (
    <section aria-label={name} data-part="flow-tool" data-tool={name} className="min-w-0">
      <Stack gap="loose">
        <Cluster>
          <PanelHeading lead={flow === null ? "Flows" : `Flows › ${flow}`} name={name} />
          <Button variant="secondary" data-action="close-tool" onClick={onClose}>
            Close
          </Button>
        </Cluster>
        {head === undefined ? null : (
          <Label as="p" tone="accent" data-part="tool-head">
            {head}
          </Label>
        )}
        {children}
      </Stack>
    </section>
  );
}

/** What a read on its way, or one that failed, says; null once it is read. */
export function ReadNote<T>({ read, what }: { read: ReadState<T>; what: string }) {
  if (read.state === "read") {
    return null;
  }
  return read.state === "reading" ? (
    <Pane.Note tone="muted" role="status" data-part="tool-reading">
      {`Reading ${what}…`}
    </Pane.Note>
  ) : (
    <Pane.Note tone="danger" role="status" data-part="tool-failed">
      {`Not read: ${read.why}`}
    </Pane.Note>
  );
}
