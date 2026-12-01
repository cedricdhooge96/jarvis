import { describe, expect, it } from "vitest";
import gatewayTailscale from "../../../fixtures/samples/gateway-view-tailscale.json";
import type { GatewayView } from "../protocol/generated/GatewayView";
import type { RemoteChange } from "../protocol/generated/RemoteChange";
import { changedByWords, changeNotice, myDefaultsChangesOf, openChanges, REVOKE_CHANGE_DETAIL, setupChangesOf } from "./remoteChanges";

const sample = gatewayTailscale as GatewayView;

function change(fields: Partial<RemoteChange>): RemoteChange {
  return { ...(sample.changes[0] as RemoteChange), ...fields };
}

describe("a paired device's changes of what runs (issue #10)", () => {
  it("lists the open notices newest first, and none before a snapshot", () => {
    const gateway: GatewayView = {
      ...sample,
      changes: [change({ doc: "a", at: "2026-11-30T09:00:00.000Z" }), change({ doc: "b", open: false }), change({ doc: "c", at: "2026-11-30T09:10:00.000Z" })],
    };
    expect(openChanges(gateway).map(({ doc }) => doc)).toEqual(["c", "a"]);
    expect(openChanges(null)).toEqual([]);
  });

  it("says what changed, from which device, and how many more wait", () => {
    expect(changeNotice([change({})])).toEqual({ text: "Checks changed from Chrome on Android.", more: null });
    expect(changeNotice([change({}), change({ doc: "x" }), change({ doc: "y" })]).more).toBe("2 more changes from paired devices wait for you.");
    expect(changeNotice([change({}), change({ doc: "x" })]).more).toBe("1 more change from a paired device waits for you.");
  });

  it("names on each Setup row the device that changed it last, open or kept", () => {
    const gateway: GatewayView = {
      ...sample,
      changes: [
        change({ doc: "a", rows: ["checks", "install"], name: "Pixel 9", at: "2026-11-30T09:00:00.000Z", open: false }),
        change({ doc: "b", rows: ["checks"], at: "2026-11-30T09:05:00.000Z" }),
        change({ doc: "c", repo: "acme/other", rows: ["parts"] }),
      ],
    };
    const by = setupChangesOf(gateway, "acme/demo");
    expect(by.checks).toEqual({ name: "Chrome on Android", at: "2026-11-30T09:05:00.000Z", undo: null });
    expect(by.install).toEqual({ name: "Pixel 9", at: "2026-11-30T09:00:00.000Z", undo: null });
    expect(by.parts).toBeUndefined();
    expect(changedByWords({ name: "Pixel 9", at: "2026-11-30T09:00:00.000Z", undo: null })).toMatch(/^changed from Pixel 9 (Nov 30|Dec 1) \d\d:00$/);
  });

  it("issue #10 follow-up: names My defaults' values a device changed, and what a Revoke did to each", () => {
    const by = myDefaultsChangesOf(sample);
    expect(by.permissionMode?.name).toBe("Chrome on Android");
    expect(by.workerCeiling?.undo).toEqual({ kind: "undone", by: "1796000000200-myDefaults-revoke-00000000000000c3-2" });
    expect(by.allowList).toBeUndefined();
    expect(setupChangesOf(sample, "acme/demo").allowList?.undo).toEqual({ kind: "changedSince" });
    const at = "2026-11-30T09:00:00.000Z";
    expect(changedByWords({ name: "Pixel 9", at, undo: { kind: "undone", by: "d" } })).toMatch(/ · undone on Revoke$/);
    expect(changedByWords({ name: "Pixel 9", at, undo: { kind: "changedSince" } })).toMatch(/ · kept on Revoke: changed again since$/);
  });

  it("issue #10 follow-up: Revoke's confirm says it undoes the device's changes and keeps a later one", () => {
    expect(REVOKE_CHANGE_DETAIL).toContain("Every change it made since pairing is undone");
    expect(REVOKE_CHANGE_DETAIL).toContain("Always allow");
    expect(REVOKE_CHANGE_DETAIL).toContain("changed again since keeps your later change");
  });
});
