import { describe, expect, test } from "vitest";
import type { SnapshotFrame } from "../../protocol/generated/SnapshotFrame";
import { fromStore } from "../fromStore";
import { workspaceOfBatch } from "../liveBatch";
import { gatewayOf, hostOf, liveBatchOf, settingsDoc } from "./test-support";
import { settingsViewOf } from "./view";

/** The workspace of one open batch on `acme/demo` with 3 agents at once. */
function workspaceOfThree() {
  const workspace = workspaceOfBatch(liveBatchOf());
  const batch = workspace.batches["run"];
  return batch === undefined ? workspace : { ...workspace, batches: { run: { ...batch, agentsAtOnce: 3 } } };
}

const snapshotOf = (fields: Partial<SnapshotFrame> = {}): SnapshotFrame =>
  ({
    rev: 4,
    engineVersion: "0.4.0",
    state: { workspace: workspaceOfThree(), items: {}, questions: {} },
    inbox: [settingsDoc({})],
    hosts: [hostOf("local")],
    hostCandidates: [],
    github: { state: "ok" },
    gateway: gatewayOf({ enabled: true }),
    repos: [],
    holds: [{ item: "acme-demo-31", reason: "NO FREE MACHINE" }],
    ...fields,
  }) as SnapshotFrame;

describe("settingsViewOf", () => {
  test("Settings' view is the snapshot's facts and App's own reads", () => {
    const snapshot = snapshotOf({ engineVersion: "0.5.1" });
    const stored = fromStore(snapshot.state, snapshot.inbox);

    const view = settingsViewOf({ snapshot, stored, role: "desktop" });

    // The open batch's repositories, and each batch's name by its id (What holds work now names it).
    expect(view.batchRepos).toEqual(liveBatchOf().repos);
    expect(view.batchNames).toEqual({ run: stored.workspace?.batches["run"]?.name });
    expect(view.items).toBe(stored.items);
    expect(view.parked).toBe(stored.parked);
    expect(view.usage).toBe(stored.workspace?.usage ?? null);
    expect(view.holds).toBe(snapshot.holds);
    expect(view.inbox).toBe(snapshot.inbox);
    expect(view.hosts).toBe(snapshot.hosts);
    expect(view.repos).toBe(snapshot.repos);
    expect(view.gateway).toBe(snapshot.gateway);
    expect(view.github).toEqual({ state: "ok" });
    expect(view.engineVersion).toBe("0.5.1");
    expect(view.role).toBe("desktop");
  });

  test("before the first snapshot the view holds nothing", () => {
    const view = settingsViewOf({ snapshot: null, stored: fromStore(null, []), role: "desktop" });

    expect(view).toMatchObject({ batchRepos: [], batchNames: {}, items: [], inbox: [], hosts: [], repos: [], gateway: null, github: null, holds: [], engineVersion: null, resources: null, callHolds: [] });
  });

  test("the sweep's resources and the model calls that wait come from the snapshot (board 3.13)", () => {
    const resources = [{ kind: "unknown" as const, host: "nas" }];
    const callHolds = [{ what: "setup" as const, repo: "acme/demo", host: "nas", reason: "waits for a model place on nas", wait: "callPlace" as const }];
    const view = settingsViewOf({ snapshot: snapshotOf({ resources, callHolds }), stored: fromStore(null, []), role: "desktop" });

    expect([view.resources, view.callHolds]).toEqual([resources, callHolds]);
  });
});
