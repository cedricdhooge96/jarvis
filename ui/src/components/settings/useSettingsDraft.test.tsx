import { act, renderHook, waitFor } from "@testing-library/react";
import { useSyncExternalStore } from "react";
import { afterEach, describe, expect, test } from "vitest";
import { startHud, type HudRuntime } from "../../boot";
import { fromStore } from "../../model/fromStore";
import { inboxId } from "../../model/inboxDocs";
import { inboxRepoSettings } from "../../model/repoSettings";
import { settingsOf, type Setting } from "../../model/settings/settings";
import { settingsViewOf, type SettingsView } from "../../model/settings/view";
import type { ErrorCode } from "../../protocol/generated/ErrorCode";
import type { Fixture } from "../../protocol/generated/Fixture";
import type { GatewayView } from "../../protocol/generated/GatewayView";
import type { InboxDoc } from "../../protocol/generated/InboxDoc";
import type { Request } from "../../protocol/generated/Request";
import { GATEWAY_OFF } from "../../transport/fixture";
import type { Send } from "../send";
import { FIXED_NOW, manualClock, RecordingTransport, recordingPlayer, SAMPLES, seeded } from "../test-support";
import { useSettingsDraft } from "./useSettingsDraft";

const LIVE = { ...SAMPLES.batch, state: "working" as const, repos: ["acme/api", "acme/demo"] };

/** The setting staged where the agents' row was before protocol 9 (Ruling R4): acme/api's Lowest model, its doc the first step. */
const FLOOR = "repo:acme/api:workerFloor";

/** What `key`'s setting holds now in `view`. */
const liveOf = (view: SettingsView, key: string) => settingsOf(view).find((each) => each.key === key)?.live;

const running: HudRuntime[] = [];
afterEach(() => {
  for (const runtime of running.splice(0)) {
    runtime.stop();
  }
});

/** The hook over a fake engine on `fixture`, with Settings' view of the store's newest snapshot, as `App` builds it. */
function harness({ fixture = seeded({ batch: LIVE }), gateway = GATEWAY_OFF, failNext, wrap }: { fixture?: Fixture; gateway?: GatewayView; failNext?: ErrorCode; wrap?(send: Send): Send } = {}) {
  const transport = new RecordingTransport(fixture, { gateway, ...(failNext ? { failNext } : {}) });
  const clock = manualClock(fixture.now);
  const runtime = startHud({ transport, clock, shell: null, player: recordingPlayer().player });
  running.push(runtime);
  const readView = (): SettingsView => {
    const snapshot = runtime.store.getSnapshot().snapshot;
    return settingsViewOf({ snapshot, stored: fromStore(snapshot?.state, snapshot?.inbox ?? []), role: "desktop" });
  };
  const send = wrap ? wrap(runtime.store.send) : runtime.store.send;
  const hook = renderHook(() => {
    useSyncExternalStore(runtime.store.subscribe, runtime.store.getSnapshot);
    return useSettingsDraft({ open: true, view: readView(), readView, send, now: clock.now });
  });
  const setting = (key: string): Setting => {
    const found = settingsOf(readView()).find((each) => each.key === key);
    if (!found) {
      throw new Error(`no setting ${key}`);
    }
    return found;
  };
  const stage = (key: string, value: Parameters<typeof hook.result.current.stage>[1]) => act(() => hook.result.current.stage(setting(key), value));
  return { transport, hook, readView, stage };
}

/** One write the hook made: a doc it added, or a `gateway.set`'s switch, port and pair by itself. */
type Write = { req: string; doc: InboxDoc } | { req: string; gateway: [boolean | undefined, number | undefined, boolean | undefined] };

/** The writes the hook made: each doc it added and each `gateway.set`, in order. */
function writes(sent: readonly Request[]): Write[] {
  return sent.flatMap((request): Write[] => {
    if (request.type === "inbox.add") {
      return [{ req: request.req, doc: request.doc }];
    }
    return request.type === "gateway.set" ? [{ req: request.req, gateway: [request.enabled, request.port, request.pairByItself] }] : [];
  });
}

describe("useSettingsDraft", () => {
  test("a staged value is a change and nothing is sent before Apply", async () => {
    const { transport, hook, stage } = harness();
    await waitFor(() => expect(hook.result.current.mode).toBeNull());

    stage(FLOOR, "c2/medium");
    stage("repo:acme/demo:workerCeiling", "c2/high");

    expect(hook.result.current.mode).toBe("staged");
    expect(hook.result.current.changes.map(({ label, from, to }) => [label, from, to])).toEqual([
      ["Lowest model", "default (haiku, medium)", "sonnet, medium"],
      ["Highest model", "default (opus, high)", "sonnet, high"],
    ]);
    expect(writes(transport.sent)).toEqual([]);
  });

  test("staging the live value back removes the change", async () => {
    const { hook, stage } = harness();
    await waitFor(() => expect(hook.result.current.mode).toBeNull());

    stage(FLOOR, "c2/medium");
    stage(FLOOR, null);

    expect([hook.result.current.draft.size, hook.result.current.mode]).toEqual([0, null]);
  });

  test("Apply sends the steps in order, each with a fresh req, and each settled key leaves the draft", async () => {
    const { transport, hook, stage, readView } = harness();
    await waitFor(() => expect(hook.result.current.mode).toBeNull());
    stage("remote.pairByItself", false);
    stage("repo:acme/demo:workerCeiling", "c2/high");
    stage("repo:acme/api:workerFloor", "c2/medium");

    let applied = false;
    await act(async () => {
      applied = await hook.result.current.apply();
    });

    const sent = writes(transport.sent);
    expect(sent.map((write) => ("doc" in write ? [write.doc.kind, "repo" in write.doc ? write.doc.repo : null] : ["gateway.set", write.gateway]))).toEqual([
      ["repoSettings", "acme/api"],
      ["repoSettings", "acme/demo"],
      ["gateway.set", [undefined, undefined, false]],
    ]);
    expect(new Set(sent.map(({ req }) => req)).size).toBe(3);
    expect(applied).toBe(true);
    expect([hook.result.current.mode, hook.result.current.draft.size, hook.result.current.busy]).toEqual(["applied", 0, false]);
    expect(hook.result.current.changes.map(({ label }) => label)).toEqual(["Lowest model", "Highest model", "Pair by itself"]);
    expect(liveOf(readView(), FLOOR)).toBe("c2/medium");
  });


  test("a reply that is not ok stops the run with its message, and keeps the change", async () => {
    const { hook, stage } = harness({ failNext: "invalid" });
    await waitFor(() => expect(hook.result.current.mode).toBeNull());
    stage("remote.pairByItself", false);

    await act(async () => {
      await hook.result.current.apply();
    });

    expect([hook.result.current.mode, hook.result.current.notes, hook.result.current.draft.size]).toEqual(["failed", ["Not applied: Pair by itself: injected failure."], 1]);
  });

  test("a send that throws stops the run with its message", async () => {
    const { transport, hook, stage } = harness();
    await waitFor(() => expect(hook.result.current.mode).toBeNull());
    stage(FLOOR, "c2/medium");
    transport.rejectNext(new Error("the engine stopped"));

    await act(async () => {
      await hook.result.current.apply();
    });

    // The engine never answered: nothing it refused (S3).
    expect([hook.result.current.mode, hook.result.current.heading, hook.result.current.notes]).toEqual(["failed", "Not applied", ["Not applied: Lowest model: the engine stopped."]]);
  });



  test("an engine restart mid-run: the store sends the doc again, the hook sends it once", async () => {
    let calls = 0;
    const { transport, hook, stage } = harness({
      wrap: (send) => (request) => {
        calls += 1;
        return send(request);
      },
    });
    await waitFor(() => expect(hook.result.current.mode).toBeNull());
    stage(FLOOR, "c2/medium");

    let applying: Promise<boolean> = Promise.resolve(false);
    act(() => {
      applying = hook.result.current.apply();
      transport.restart();
    });
    await act(async () => {
      await applying;
    });

    expect(hook.result.current.mode).toBe("applied");
    expect(calls).toBe(1);
    expect(writes(transport.sent).map(({ req }) => req)).toEqual([writes(transport.sent)[0]?.req, writes(transport.sent)[0]?.req]);
    expect(transport.inbox().filter((doc) => doc.kind === "repoSettings")).toHaveLength(1);
  });


  test("Undo of a value staged before another device changed it: the bar names the other device's value it put back, which is no kept change", async () => {
    const { transport, hook, stage, readView } = harness();
    await waitFor(() => expect(hook.result.current.mode).toBeNull());
    stage(FLOOR, "c2/medium");
    // Another device sets acme/api's Lowest model here to its default's value.
    const doc = inboxRepoSettings("acme/api", { workerFloor: "c1/medium" }, FIXED_NOW - 1);
    await act(async () => {
      await transport.send({ type: "inbox.add", req: "other-device", id: inboxId(doc), doc });
    });
    await act(async () => {
      await hook.result.current.apply();
    });

    await act(async () => {
      await hook.result.current.undo();
    });

    expect([hook.result.current.mode, hook.result.current.heading, hook.result.current.notes]).toEqual([
      "undone",
      "1 change undone",
      ["Lowest model went back to haiku, medium, which another device had set."],
    ]);
    expect(liveOf(readView(), FLOOR)).toBe("c1/medium");
  });

  test("a staged edit ends the applied bar", async () => {
    const { hook, stage } = harness();
    await waitFor(() => expect(hook.result.current.mode).toBeNull());
    stage(FLOOR, "c2/medium");
    await act(async () => {
      await hook.result.current.apply();
    });

    stage("repo:acme/demo:workerCeiling", "c2/high");

    expect([hook.result.current.mode, hook.result.current.changes.map(({ label }) => label)]).toEqual(["staged", ["Highest model"]]);
  });

  test("Dismiss hides the applied bar and sends nothing: the change stays applied, and its Undo goes with the bar", async () => {
    const { transport, hook, stage, readView } = harness();
    await waitFor(() => expect(hook.result.current.mode).toBeNull());
    stage(FLOOR, "c2/medium");
    await act(async () => {
      await hook.result.current.apply();
    });
    const sent = transport.sent.length;
    const before = [hook.result.current.mode, hook.result.current.dismissable];

    let hid = false;
    act(() => {
      hid = hook.result.current.dismiss();
    });

    expect([before, hid]).toEqual([["applied", true], true]);
    expect([hook.result.current.mode, hook.result.current.undoable, hook.result.current.dismissable, hook.result.current.changes]).toEqual([null, false, false, []]);
    expect([liveOf(readView(), FLOOR), transport.sent.length]).toEqual(["c2/medium", sent]);
    // Undo went with the bar: a late press sends nothing.
    await act(async () => {
      await hook.result.current.undo();
    });
    expect([transport.sent.length, liveOf(readView(), FLOOR)]).toEqual([sent, "c2/medium"]);
  });

  test("Dismiss hides an Undo's result too", async () => {
    const { hook, stage } = harness();
    await waitFor(() => expect(hook.result.current.mode).toBeNull());
    stage(FLOOR, "c2/medium");
    await act(async () => {
      await hook.result.current.apply();
    });
    await act(async () => {
      await hook.result.current.undo();
    });
    const before = [hook.result.current.mode, hook.result.current.dismissable];

    act(() => hook.result.current.dismiss());

    expect(before).toEqual(["undone", true]);
    expect(hook.result.current.mode).toBeNull();
  });

  test("a staged bar is not dismissable, one staged over the last Apply's bar too: Apply or Discard end it", async () => {
    const { transport, hook, stage } = harness();
    await waitFor(() => expect(hook.result.current.mode).toBeNull());
    stage(FLOOR, "c2/medium");
    const staged = [hook.result.current.mode, hook.result.current.dismissable];
    const release = transport.hold();
    let applying: Promise<boolean> = Promise.resolve(false);
    act(() => {
      applying = hook.result.current.apply();
    });
    // Staged while the Apply waits: once it lands the staged change wins the bar.
    stage("repo:acme/demo:workerCeiling", "c2/high");
    await act(async () => {
      release();
      await applying;
    });

    expect(staged).toEqual(["staged", false]);
    expect([hook.result.current.mode, hook.result.current.dismissable]).toEqual(["staged", false]);
  });

  test("no Dismiss while an Undo waits: its bar stays, and the Undo's result shows", async () => {
    const { transport, hook, stage } = harness();
    await waitFor(() => expect(hook.result.current.mode).toBeNull());
    stage(FLOOR, "c2/medium");
    await act(async () => {
      await hook.result.current.apply();
    });
    const release = transport.hold();
    let undoing: Promise<void> = Promise.resolve();
    act(() => {
      undoing = hook.result.current.undo();
    });
    const waiting = [hook.result.current.mode, hook.result.current.busy, hook.result.current.dismissable];
    // A press that hides nothing says so: the caller moves no focus for it.
    let hid = true;
    act(() => {
      hid = hook.result.current.dismiss();
    });
    const afterWaitingDismiss = [hook.result.current.mode, hid];
    await act(async () => {
      release();
      await undoing;
    });

    expect(waiting).toEqual(["applied", true, false]);
    expect(afterWaitingDismiss).toEqual(["applied", false]);
    expect(hook.result.current.mode).toBe("undone");
  });


  test("a value staged while an Apply waits stays staged once it lands: the bar offers its Apply", async () => {
    const { transport, hook, stage } = harness();
    await waitFor(() => expect(hook.result.current.mode).toBeNull());
    stage(FLOOR, "c2/medium");
    const release = transport.hold();
    let applying: Promise<boolean> = Promise.resolve(false);
    act(() => {
      applying = hook.result.current.apply();
    });

    stage("repo:acme/demo:workerCeiling", "c2/high");
    await act(async () => {
      release();
      await applying;
    });

    expect([hook.result.current.mode, hook.result.current.changes.map(({ label }) => label), hook.result.current.undoable]).toEqual(["staged", ["Highest model"], false]);
  });

  test("a staged edit after a failed Apply clears its stale reason", async () => {
    const { transport, hook, stage } = harness();
    await waitFor(() => expect(hook.result.current.mode).toBeNull());
    stage(FLOOR, "c2/medium");
    transport.rejectNext(new Error("the engine stopped"));
    await act(async () => {
      await hook.result.current.apply();
    });

    stage("repo:acme/demo:workerCeiling", "c2/high");

    expect([hook.result.current.mode, hook.result.current.notes]).toEqual(["staged", []]);
  });


  test("a key put back to its live value during the Apply stays unstaged when a later step fails", async () => {
    const { transport, hook, stage } = harness();
    await waitFor(() => expect(hook.result.current.mode).toBeNull());
    stage(FLOOR, "c2/medium");
    stage("repo:acme/demo:workerCeiling", "c2/high");
    const release = transport.hold();
    let applying: Promise<boolean> = Promise.resolve(false);
    act(() => {
      applying = hook.result.current.apply();
    });

    // acme/api's doc waits; the user puts acme/demo's rule back, and its doc is refused.
    stage("repo:acme/demo:workerCeiling", null);
    transport.rejectNext(new Error("the engine stopped"));
    await act(async () => {
      release();
      await applying;
    });

    expect([...hook.result.current.draft.keys()]).toEqual([]);
    expect(hook.result.current.mode).toBeNull();
  });

  test("two Apply calls in one tick run once", async () => {
    let calls = 0;
    const { hook, stage } = harness({
      wrap: (send) => (request) => {
        calls += 1;
        return send(request);
      },
    });
    await waitFor(() => expect(hook.result.current.mode).toBeNull());
    stage(FLOOR, "c2/medium");

    await act(async () => {
      const apply = hook.result.current.apply;
      await Promise.all([apply(), apply()]);
    });

    expect(calls).toBe(1);
    expect(hook.result.current.mode).toBe("applied");
  });

  test("Discard while an Apply waits drops the draft, and the late reply changes nothing (Ruling SP-10)", async () => {
    const { transport, hook, stage } = harness();
    await waitFor(() => expect(hook.result.current.mode).toBeNull());
    stage(FLOOR, "c2/medium");
    stage("repo:acme/demo:workerCeiling", "c2/high");
    const release = transport.hold();

    let applying: Promise<boolean> = Promise.resolve(false);
    act(() => {
      applying = hook.result.current.apply();
    });
    expect(hook.result.current.busy).toBe(true);
    act(() => hook.result.current.discard());
    const discarded = [hook.result.current.mode, hook.result.current.busy, hook.result.current.draft.size];
    await act(async () => {
      release();
      await applying;
    });

    expect(discarded).toEqual([null, false, 0]);
    expect([hook.result.current.mode, hook.result.current.draft.size, hook.result.current.notes]).toEqual([null, 0, []]);
    // The run stopped with the late reply: acme/demo's doc was never sent.
    expect(writes(transport.sent).map((write) => ("doc" in write ? [write.doc.kind, "repo" in write.doc ? write.doc.repo : null] : ["gateway.set"]))).toEqual([["repoSettings", "acme/api"]]);
  });

});
