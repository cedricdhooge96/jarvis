import { describe, expect, test } from "vitest";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { HudState } from "../protocol/generated/HudState";
import { fromStore } from "./fromStore";
import { mayWithdraw } from "./request";

/** A taken `addWork` doc of `refs` (one by default) with Jarvis's `note` and the Items it made. */
function addWork(id: string, note: string | null, refs: string[] = ["acme/secret#5"], items: string[] = []): InboxEntry {
  return {
    id,
    kind: "addWork",
    refs,
    items,
    hold: false,
    at: "2026-11-21T10:00:00.000Z",
    doneAt: "2026-11-21T10:00:01.000Z",
    note,
  } as InboxEntry;
}

describe("Add work's FAILS (board 4.1, P3 Task 8)", () => {
  test("a noted addWork doc shows as a rejected request with the code host's reason, and is dismissed", () => {
    const note = "No access: acme/secret#5 is not readable with this token";
    const { requests } = fromStore(null, [addWork("1795255200000-addWork-a", note), addWork("1795255200001-addWork-b", null)]);
    expect(requests).toHaveLength(1);
    const [failed] = requests;
    expect(failed).toMatchObject({ id: "1795255200000-addWork-a", status: "rejected", note, text: "Add work: acme/secret#5" });
    expect(mayWithdraw(failed!)).toBe(true);
  });

  test("a doc whose Items are in the state is noted, naming only the links that did not come in (fix round 1, I3)", () => {
    const note = "link 2: not an issue: write owner/repo#n or an issue link; No access: acme/secret#5 is not readable with this token";
    const doc = addWork("1795255200002-addWork-c", note, ["acme/demo#4", "the login page", "acme/secret#5"], ["acme-demo-4"]);
    const [noted] = fromStore(stateWith(["acme-demo-4"]), [doc]).requests;
    expect(noted).toMatchObject({ status: "noted", text: "Add work: the login page acme/secret#5", note });
    expect(mayWithdraw(noted!)).toBe(true);
  });

  test("a doc whose every link failed is rejected: the engine left none in items (fix round 2, I3b)", () => {
    const note = "No access: acme/secret#5 is not readable with this token";
    const doc = addWork("1795255200003-addWork-d", note, ["acme/secret#5"], []);
    const [rejected] = fromStore(stateWith([]), [doc]).requests;
    expect(rejected).toMatchObject({ status: "rejected", text: "Add work: acme/secret#5" });
  });

  test("a doc with a link still being read is noted, not rejected, naming only the failed link (fix round 3)", () => {
    // A's read failed (the engine took it out of items); B is in items, its read still running: no Item yet.
    const note = "No access: acme/secret#5 is not readable with this token";
    const doc = addWork("1795255200005-addWork-f", note, ["acme/secret#5", "acme/demo#7"], ["acme-demo-7"]);
    const [noted] = fromStore(stateWith([]), [doc]).requests;
    expect(noted).toMatchObject({ status: "noted", text: "Add work: acme/secret#5" });
  });

  test("a note naming #45 does not name #4 (fix round 2, I3b)", () => {
    const note = "acme/demo#45 is closed";
    const doc = addWork("1795255200004-addWork-e", note, ["acme/demo#4", "acme/demo#45"], ["acme-demo-4"]);
    const [noted] = fromStore(stateWith(["acme-demo-4"]), [doc]).requests;
    expect(noted).toMatchObject({ status: "noted", text: "Add work: acme/demo#45" });
  });
});

/** A state holding the Items `ids` (only their ids matter here). */
function stateWith(ids: string[]): HudState {
  return { items: Object.fromEntries(ids.map((id) => [id, {}])), questions: {}, repos: {}, sessionLogs: {}, workspace: { batches: {}, looseBeganAt: null, paused: null } } as unknown as HudState;
}
