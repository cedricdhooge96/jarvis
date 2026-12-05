/**
 * Settings' view (spec §4 to §6): what the registry, the draft and the rail read, built in one place
 * from what `App` already holds: the snapshot and `fromStore`'s read of it.
 * Pure: no React, no transport.
 */
import type { CallHold } from "../../protocol/generated/CallHold";
import type { ClassLabels } from "../../protocol/generated/ClassLabels";
import type { GatewayView } from "../../protocol/generated/GatewayView";
import type { GithubState } from "../../protocol/generated/GithubState";
import type { HoldLine } from "../../protocol/generated/HoldLine";
import type { HostView } from "../../protocol/generated/HostView";
import type { HudState } from "../../protocol/generated/HudState";
import type { InboxEntry } from "../../protocol/generated/InboxEntry";
import type { MyDefaultsView } from "../../protocol/generated/MyDefaultsView";
import type { RepoFlows } from "../../protocol/generated/RepoFlows";
import type { ItemId } from "../../protocol/generated/ItemId";
import type { MachineResources } from "../../protocol/generated/MachineResources";
import type { RepoView } from "../../protocol/generated/RepoView";
import type { SnapshotFrame } from "../../protocol/generated/SnapshotFrame";
import type { Usage } from "../../protocol/generated/Usage";
import type { Role } from "../role";
import type { StoreInputs, StoredItem } from "../types";

export type SettingsView = {
  /** The repositories of every booting or open batch (`Batch.repos`): Settings lists each, connected or not. */
  batchRepos: readonly string[];
  /** Each batch's name by its id: "What holds work now" names an Item's batch. */
  batchNames: Readonly<Record<string, string>>;
  items: readonly StoredItem[];
  /** The Items the user parked (`parkedItems`): neither started nor held by the dispatch. */
  parked: ReadonlySet<ItemId>;
  /** The account's usage as the last call showed it (`workspace.usage`); null with none read. */
  usage: Usage | null;
  /** What holds work now (the snapshot's `holds`, board 5.16): each held Item and why; none before the first snapshot. */
  holds: readonly HoldLine[];
  /** The snapshot's inbox slice: each repository's newest `repoSettings` doc, a taken doc's note. */
  inbox: readonly InboxEntry[];
  hosts: readonly HostView[];
  /**
   * What the sweep found on each machine (the snapshot's `resources`, bounded resources, board 3.13): null while the
   * engine sends none (before its first sweep, and under the write guard).
   */
  resources: readonly MachineResources[] | null;
  /** The model calls of no Item that wait for a model place (the snapshot's `callHolds`): the resource panel lists them. */
  callHolds: readonly CallHold[];
  /** The connected repositories, each with its Setup; none before the first snapshot. */
  repos: readonly RepoView[];
  /** Where each connected repository's Setup stands, with its proposal (`HudState.repos`): the Setup tab shows a proposal that waits. */
  repoEntries: NonNullable<HudState["repos"]>;
  /** The gateway; null before the first snapshot. */
  gateway: GatewayView | null;
  /** GitHub's state; null before the first snapshot (nothing read yet, not a stand-in "ok"). */
  github: GithubState | null;
  /** The engine's version (`SnapshotFrame.engineVersion`, spec S6); null before the first snapshot. */
  engineVersion: string | null;
  /** The provider's name for each model class (`SnapshotFrame.classes`); null before the first snapshot. */
  classes: ClassLabels | null;
  /** Each repository's flows (`SnapshotFrame.flows`, user-flow P4): every value with its source, no prompt's text. */
  flows: Readonly<Record<string, RepoFlows | undefined>>;
  /** My defaults (`SnapshotFrame.myDefaults`); null before the first snapshot. */
  myDefaults: MyDefaultsView | null;
  role: Role;
};

/** The repositories of each booting or open batch, in the order the batches began, each once. */
function batchReposOf(workspace: StoreInputs["workspace"]): string[] {
  const open = Object.values(workspace?.batches ?? {}).filter((batch) => batch !== undefined && (batch.state === "booting" || batch.state === "open"));
  return [...new Set(open.flatMap((batch) => batch?.repos ?? []))];
}

/** Settings' view of the snapshot, `fromStore`'s read of it and the HUD's role. */
export function settingsViewOf({ snapshot, stored, role }: { snapshot: SnapshotFrame | null; stored: StoreInputs; role: Role }): SettingsView {
  return {
    batchRepos: batchReposOf(stored.workspace),
    batchNames: Object.fromEntries(Object.values(stored.workspace?.batches ?? {}).flatMap((batch) => (batch === undefined ? [] : [[batch.id, batch.name]]))),
    items: stored.items,
    parked: stored.parked,
    usage: stored.workspace?.usage ?? null,
    holds: snapshot?.holds ?? [],
    inbox: snapshot?.inbox ?? [],
    hosts: snapshot?.hosts ?? [],
    resources: snapshot?.resources ?? null,
    callHolds: snapshot?.callHolds ?? [],
    repos: snapshot?.repos ?? [],
    repoEntries: snapshot?.state?.repos ?? {},
    gateway: snapshot?.gateway ?? null,
    github: snapshot?.github ?? null,
    engineVersion: snapshot?.engineVersion ?? null,
    classes: snapshot?.classes ?? null,
    flows: snapshot?.flows ?? {},
    myDefaults: snapshot?.myDefaults ?? null,
    role,
  };
}
