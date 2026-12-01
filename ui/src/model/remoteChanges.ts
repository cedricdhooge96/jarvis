/**
 * A paired device's changes of what runs (issue #10, the engine's `remote_edit`): while the desktop's switch "Paired
 * devices can change commands and instructions" is on, a paired device changes the Setup's command rows, permissions and
 * machines and a repository's flow texts, own steps and step 9. The engine keeps each change with its device
 * (`GatewayView.changes`): the desktop's notice shows each open one with Revoke (`gateway.revoke` of its device: its access
 * ends) and Keep (`gateway.keep`: the notice closes), and each Setup row names the device that changed it last. Pure: no DOM.
 */
import type { GatewayView } from "../protocol/generated/GatewayView";
import type { RemoteChange } from "../protocol/generated/RemoteChange";
import type { SetupRow } from "../protocol/generated/SetupRow";
import { clockTime } from "./time";

/** The changes whose desktop notice is open, newest first; none before the first snapshot. */
export function openChanges(gateway: GatewayView | null): RemoteChange[] {
  return (gateway?.changes ?? []).filter(({ open }) => open).toSorted((a, b) => Date.parse(b.at) - Date.parse(a.at));
}

/** The notice of the newest open change, `changes[0]`: "Checks changed from Pixel.", and how many more wait behind it. */
export function changeNotice(changes: readonly RemoteChange[]): { text: string; more: string | null } {
  const [newest] = changes;
  const more = changes.length - 1;
  return {
    text: newest === undefined ? "" : `${newest.what} changed from ${newest.name}.`,
    more: more <= 0 ? null : more === 1 ? "1 more change from a paired device waits for you." : `${more} more changes from paired devices wait for you.`,
  };
}

/** What Revoke on a notice asks first: the device loses its access; the change stays until the user resets it. */
export const REVOKE_CHANGE_DETAIL = "It loses its access at once and must pair again. The change stays: Reset it here to undo it.";

/** Who changed a setting from a paired device last, and when (`Setting.changedBy`). */
export type ChangedBy = { name: string; at: string };

/** Each Setup row of `repo` a paired device changed, with the device that changed it last and when (kept or not). */
export function setupChangesOf(gateway: GatewayView | null, repo: string): Partial<Record<SetupRow, ChangedBy>> {
  const by: Partial<Record<SetupRow, ChangedBy>> = {};
  const changes = (gateway?.changes ?? []).filter((change) => change.repo === repo).toSorted((a, b) => Date.parse(a.at) - Date.parse(b.at));
  for (const change of changes) {
    for (const row of change.rows) {
      by[row] = { name: change.name, at: change.at };
    }
  }
  return by;
}

/** A setting's history line of its last change from a paired device, its day and time: "changed from Pixel 9 Nov 30 09:05". */
export function changedByWords({ name, at }: ChangedBy): string {
  const day = new Date(at).toLocaleDateString("en-US", { month: "short", day: "numeric" });
  return `changed from ${name} ${day} ${clockTime(at)}`;
}
