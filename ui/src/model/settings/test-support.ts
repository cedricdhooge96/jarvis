/**
 * Test-only examples of Settings' view, in the spec's words: an open batch on `acme/demo`, the gateway
 * off on its default port, one local host, the default profile. Never imported by the HUD.
 */
import batchJson from "../liveBatch.sample.json";
import type { DeviceId } from "../../protocol/generated/DeviceId";
import type { DeviceView } from "../../protocol/generated/DeviceView";
import type { GatewayView } from "../../protocol/generated/GatewayView";
import type { HostState } from "../../protocol/generated/HostState";
import type { HostView } from "../../protocol/generated/HostView";
import type { InboxEntry } from "../../protocol/generated/InboxEntry";
import type { InboxId } from "../../protocol/generated/InboxId";
import type { ItemId } from "../../protocol/generated/ItemId";
import type { LiveBatch } from "../liveBatch";
import type { StoredItem } from "../types";
import type { SettingsView } from "./view";

/** A live batch on `acme/demo`, in the old readers' shape (its repositories are the view's `batchRepos`). */
export const liveBatchOf = (fields: Partial<LiveBatch> = {}): LiveBatch => ({ ...(batchJson as LiveBatch), state: "working", ...fields });

/** The gateway off on 18765 with no device. */
export const gatewayOf = (fields: Partial<GatewayView> = {}): GatewayView => ({
  enabled: false,
  port: 18765,
  listening: false,
  error: null,
  pairByItself: true,
  channel: "loopback",
  tailscale: { state: { kind: "missing" }, dnsName: null, login: null, tagged: false, serve: { kind: "off" } },
  asks: [],
  devices: [],
  devicesChangeWhatRuns: false,
  changes: [],
  ...fields,
});

/** A paired device named `name`. */
export const deviceOf = (name: string, connected = false): DeviceView => ({
  id: `dev-${name}` as DeviceId,
  name,
  pairedBy: "code", pairedAt: "2026-11-10T09:00:00Z",
  lastSeenAt: "2026-11-10T09:00:00Z",
  connected,
});

/** A host named `name` in `state`. */
export const hostOf = (name: string, state: HostState = { type: "ok" }): HostView =>
  ({ name, kind: name === "local" ? "local" : "wsl", settings: { agents: true }, state, probe: null, auth: null, clones: [], cloneRoots: [], awaited: false }) as unknown as HostView;

/** Settings' view of an open batch on `acme/demo` on a desktop, with `fields` over it. */
export function viewOf(fields: Partial<SettingsView> = {}): SettingsView {
  return {
    batchRepos: [...liveBatchOf().repos],
    batchNames: { run: "My iteration in acme/6" },
    items: [],
    parked: new Set(),
    usage: null,
    holds: [],
    inbox: [],
    hosts: [hostOf("local")],
    resources: null,
    callHolds: [],
    repos: [],
    repoEntries: {},
    gateway: gatewayOf(),
    github: { state: "ok" },
    engineVersion: "0.4.0",
    classes: { c1: "haiku", c2: "sonnet", c3: "opus", c4: "fable" },
    flows: {},
    myDefaults: null,
    role: "desktop",
    ...fields,
  };
}

/** A taken `repoSettings` doc of `repo` at `at`; its id from its time and repository. */
export function repoDoc(repo: string, fields: Partial<Extract<InboxEntry, { kind: "repoSettings" }>>, at = "2026-11-10T09:00:00.000Z"): InboxEntry {
  const id = `${Date.parse(at)}-repoSettings-${repo.replaceAll(/[^a-z0-9]/gi, "")}` as InboxId;
  return { id, kind: "repoSettings", repo, at, doneAt: at, note: null, ...fields };
}

/** A taken `settings` doc at `at`, with its note; `tag` tells apart two docs of one time. */
export function settingsDoc(fields: Partial<Extract<InboxEntry, { kind: "settings" }>>, at = "2026-11-10T09:00:00.000Z", tag = "a"): InboxEntry {
  return { id: `${Date.parse(at)}-settings-${tag}` as InboxId, kind: "settings", at, doneAt: at, note: null, ...fields };
}

/** An Item as `fromStore` hands it, `todo` with no Worker unless `fields` say otherwise. */
export function itemOf(id: string, fields: Partial<StoredItem> = {}): StoredItem {
  return {
    id: id as ItemId,
    n: 1,
    repo: "acme/demo",
    title: id,
    class: "todo",
    worker: null,
    pr: null,
    next: "",
    nextLine: "",
    links: [],
    history: [],
    ...fields,
  } as unknown as StoredItem;
}
