import { describe, expect, test } from "vitest";
import type { ItemId } from "../protocol/generated/ItemId";
import { canRetry, canStopAgent, commandNote } from "./commands";
import { fromStore } from "./fromStore";
import type { HistoryEntry, StoredCommand } from "./types";

const ITEM = "acme-api-5" as ItemId;
const STILL = "still no local clone of acme/api: add a clone folder in Settings, Hosts";

/** A `retry` of `item` written at minute `minute`, taken a second later with `note`, or still pending. */
function retry(minute: number, note: string | null, { item = ITEM, done = true } = {}): StoredCommand {
  const at = `2026-11-10T09:${String(minute).padStart(2, "0")}:00.000Z`;
  return {
    id: `${Date.parse(at)}-command-r`,
    type: "retry",
    item,
    status: done ? "done" : "pending",
    createdAt: at,
    doneAt: done ? at.replace(":00.000Z", ":01.000Z") : null,
    note,
  };
}

const line = (minute: number): HistoryEntry => ({ at: `2026-11-10T09:${String(minute).padStart(2, "0")}:30.000Z`, line: "rated sonnet/high" });

describe("commandNote", () => {
  test("the newest command taken with a note shows its note", () => {
    expect(commandNote(ITEM, [], [retry(1, "nothing to retry"), retry(2, STILL)])).toBe(STILL);
  });

  test("a newer command hides an older note: pending, or taken with none", () => {
    expect(commandNote(ITEM, [], [retry(1, STILL), retry(2, null, { done: false })])).toBeNull();
    expect(commandNote(ITEM, [], [retry(1, STILL), retry(2, null)])).toBeNull();
  });

  test("a history line after the note says the Item moved on", () => {
    expect(commandNote(ITEM, [line(3)], [retry(1, STILL)])).toBeNull();
    expect(commandNote(ITEM, [line(0)], [retry(1, STILL)])).toBe(STILL);
  });

  test("another Item's command is not this Item's note", () => {
    expect(commandNote(ITEM, [], [retry(1, STILL, { item: "acme-demo-15" as ItemId })])).toBeNull();
  });
});

test("fromStore carries a command's note and when it was taken", () => {
  const { commands } = fromStore(null, [
    { id: "1-command-r", kind: "command", type: "retry", item: ITEM, at: "2026-11-10T09:01:00Z", doneAt: "2026-11-10T09:01:01Z", note: STILL },
  ]);

  expect(commands).toEqual([{ id: "1-command-r", type: "retry", item: ITEM, status: "done", createdAt: "2026-11-10T09:01:00Z", doneAt: "2026-11-10T09:01:01Z", note: STILL }]);
});

describe("canStopAgent", () => {
  test("only an Item whose agent works now offers Stop the agent", () => {
    expect(canStopAgent({ worker: { state: "working", port: null } })).toBe(true);
    for (const state of ["blocked", "failed", "done"] as const) {
      expect(canStopAgent({ worker: { state, port: null } }), state).toBe(false);
    }
    expect(canStopAgent({ worker: null })).toBe(false);
  });

  // Task 17 M10: while the start is in flight no agent runs yet: no Stop the agent, no Retry.
  test("an Item whose start is in flight offers neither Stop the agent nor Retry", () => {
    expect(canStopAgent({ worker: { state: "working", port: null }, startInFlight: true })).toBe(false);
    expect([canRetry({ startInFlight: true }), canRetry({ startInFlight: false }), canRetry({})]).toEqual([false, true, true]);
  });
});
