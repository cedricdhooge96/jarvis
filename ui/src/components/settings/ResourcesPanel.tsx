import { lastReadWords, readWords, resourceRows, type ResourceGroup, type ResourceItem } from "../../model/resources";
import type { CallHold } from "../../protocol/generated/CallHold";
import type { HostView } from "../../protocol/generated/HostView";
import type { MachineResources } from "../../protocol/generated/MachineResources";
import { Pane } from "../ui/Pane";
import { ResourceList } from "../ui/ResourceList";
import { RoomLine } from "../ui/RoomLine";
import { Stack } from "../ui/Stack";

/** What the panel says while the engine sends no `resources` (before its first sweep, and under the write guard). */
const NOT_READ_YET = "Jarvis has not read the machines yet.";

/** A group's lines that start with a 76px lead ("port 5173", "pid 48211"); the others' leads are a worktree's name or a call (48px). */
const WIDE_LEADS: ReadonlySet<ResourceGroup["kind"]> = new Set(["ports", "processes", "unnamed"]);

export type ResourcesPanelProps = {
  /** The snapshot's `resources`; null when it sent none. */
  resources: readonly MachineResources[] | null;
  /** The snapshot's hosts: each machine's kind and room line. */
  hosts: readonly HostView[];
  /** The Items, for their numbers and titles. */
  items: readonly ResourceItem[];
  /** The snapshot's `callHolds`. */
  callHolds: readonly CallHold[];
  /** The clock, for an unknown machine's last read. */
  now: number;
};

/**
 * Settings › Machines › Resources (bounded resources, Task 14; board 3.13): what Jarvis made on each machine and what
 * the sweep finds there (`resourceRows`), in the board's groups, each machine with its room line; a machine Jarvis
 * cannot reach on a dashed red edge. It only reports: no control, nothing removed (Task 16 adds the removal).
 */
export function ResourcesPanel({ resources, hosts, items, callHolds, now }: ResourcesPanelProps) {
  if (resources === null) {
    return (
      <Stack data-part="resources">
        <Pane.Note tone="muted">{NOT_READ_YET}</Pane.Note>
      </Stack>
    );
  }
  const rows = resourceRows(resources, { hosts, items, callHolds });
  return (
    <Stack gap="loose" data-part="resources">
      <Pane.Note tone="muted" size="small" data-part="resources-read">
        {readWords(resources)}
      </Pane.Note>
      <ResourceList>
        {rows.map((row) =>
          row.kind === "unknown" ? (
            <ResourceList.Machine key={row.name} tone="unknown" aria-label={row.name} data-part="resource-machine" data-machine={row.name}>
              <ResourceList.Head name={row.name} platform={row.platform}>
                <ResourceList.Unreachable data-part="unreachable">{row.line}</ResourceList.Unreachable>
              </ResourceList.Head>
              <ResourceList.Note data-part="unknown-detail">{`${row.detail} ${lastReadWords(row.lastRead, now)}`}</ResourceList.Note>
            </ResourceList.Machine>
          ) : (
            <ResourceList.Machine key={row.name} tone="known" aria-label={row.name} data-part="resource-machine" data-machine={row.name}>
              <ResourceList.Head name={row.name} platform={row.platform}>
                {row.room === null ? undefined : <RoomLine disk={row.room.disk} memory={row.room.memory} low={row.room.low} />}
              </ResourceList.Head>
              {row.room?.note ? <RoomLine.Note>{row.room.note}</RoomLine.Note> : null}
              <ResourceList.Groups>
                {row.groups.map((group) => (
                  <ResourceList.Group key={group.kind} label={group.label} empty={group.empty} note={group.note} data-group={group.kind}>
                    {group.lines.map(({ key, ...line }) => (
                      <ResourceList.Line key={key} {...line} leadWidth={WIDE_LEADS.has(group.kind) ? "wide" : "short"} data-line={key} />
                    ))}
                  </ResourceList.Group>
                ))}
              </ResourceList.Groups>
            </ResourceList.Machine>
          ),
        )}
      </ResourceList>
    </Stack>
  );
}
