/**
 * A paired device's changes of what runs (issue #10, the engine's `remote_edit`): while the desktop's switch "Paired
 * devices can change commands and instructions" is on, a paired device changes the Setup's command rows, permissions and
 * machines, a repository's flow texts, own steps and step 9, My defaults, and presses ALWAYS ALLOW. The engine keeps each
 * change with its device (`GatewayView.changes`): the desktop's notice shows each open one with Revoke (`gateway.revoke`
 * of its device: its access ends and every change it made since pairing is undone, unless that setting changed again
 * since) and Keep (`gateway.keep`: the notice closes), and each setting row names the device that changed it last and
 * what a Revoke did to it. Pure: no DOM.
 */
import type { GatewayView } from "../protocol/generated/GatewayView";
import type { RemoteChange } from "../protocol/generated/RemoteChange";
import type { SetupRow } from "../protocol/generated/SetupRow";
import type { Undo } from "../protocol/generated/Undo";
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

/**
 * What Revoke on a notice asks first: the device loses its access, and every change it made is undone (the engine's
 * `revocation`), but a setting changed again since stays as it is now; an Always it added goes.
 */
export const REVOKE_CHANGE_DETAIL =
  "It loses its access at once and must pair again. Every change it made since pairing is undone, its Always allow rules too. A setting changed again since keeps your later change.";

/** Who changed a setting from a paired device last, and when, and what a Revoke of it did (`Setting.changedBy`). */
export type ChangedBy = { name: string; at: string; undo: Undo | null };

/** `changes` of one setting (a repository's, or My defaults' with `repo` null), oldest first. */
function changesOf(gateway: GatewayView | null, repo: string | null): RemoteChange[] {
  return (gateway?.changes ?? []).filter((change) => change.repo === repo).toSorted((a, b) => Date.parse(a.at) - Date.parse(b.at));
}

/** Each Setup row of `repo` a paired device changed, with the device that changed it last and when (kept or not). */
export function setupChangesOf(gateway: GatewayView | null, repo: string): Partial<Record<SetupRow, ChangedBy>> {
  const by: Partial<Record<SetupRow, ChangedBy>> = {};
  for (const change of changesOf(gateway, repo)) {
    for (const row of change.rows) {
      by[row] = { name: change.name, at: change.at, undo: change.undo };
    }
  }
  return by;
}

/** My defaults' values a paired device can change (the mode, the allow list, the highest model). */
export type MineChanged = "permissionMode" | "allowList" | "workerCeiling";

/** Each of My defaults' values a paired device changed, with the device that changed it last and when (kept or not). */
export function myDefaultsChangesOf(gateway: GatewayView | null): Partial<Record<MineChanged, ChangedBy>> {
  const by: Partial<Record<MineChanged, ChangedBy>> = {};
  for (const change of changesOf(gateway, null)) {
    const changed = { name: change.name, at: change.at, undo: change.undo };
    for (const row of change.rows) {
      if (row === "permissionMode" || row === "allowList") {
        by[row] = changed;
      }
    }
    if (change.highestModel) {
      by.workerCeiling = changed;
    }
  }
  return by;
}

/** What a Revoke did to a change, after its line: undone, or left as the setting changed again since. */
const UNDO_WORDS: Record<Undo["kind"], string> = {
  undone: "undone on Revoke",
  changedSince: "kept on Revoke: changed again since",
};

/** A setting's history line of its last change from a paired device, its day and time: "changed from Pixel 9 Nov 30 09:05". */
export function changedByWords({ name, at, undo }: ChangedBy): string {
  const day = new Date(at).toLocaleDateString("en-US", { month: "short", day: "numeric" });
  const line = `changed from ${name} ${day} ${clockTime(at)}`;
  return undo === null ? line : `${line} · ${UNDO_WORDS[undo.kind]}`;
}
