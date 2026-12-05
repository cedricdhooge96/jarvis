import { workspaceOfBatch } from "../model/liveBatch";
import { describe, expect, test } from "vitest";
import type { AssetMeta } from "../protocol/generated/AssetMeta";
import type { EngineStatus } from "../protocol/generated/EngineStatus";
import type { GatewayView } from "../protocol/generated/GatewayView";
import type { GithubState } from "../protocol/generated/GithubState";
import type { HudState } from "../protocol/generated/HudState";
import type { RelayFrame } from "../protocol/generated/RelayFrame";
import type { SnapshotFrame } from "../protocol/generated/SnapshotFrame";
import type { Reply } from "../protocol/generated/Reply";
import type { Request } from "../protocol/generated/Request";
import { FixtureTransport, GATEWAY_OFF, loadFixture } from "../transport/fixture";
import type { Transport } from "../transport/transport";
import { createStore, EngineUnavailableError } from "./store";
import { defaultMyDefaults } from "../transport/fixtureViews";

const EMPTY_HUD: HudState = { workspace: workspaceOfBatch(null), items: {}, questions: {} };

/**
 * A transport the test drives by hand: it records what the store sends and delivers
 * whatever frames the test pushes, in any order a real channel could deliver them.
 */
class ScriptedTransport implements Transport {
  readonly sent: Request[] = [];
  readonly #listeners = new Set<(frame: RelayFrame) => void>();
  readonly #pending = new Map<string, (reply: Reply) => void>();

  send(request: Request): Promise<Reply> {
    this.sent.push(request);
    return new Promise((resolve) => this.#pending.set(request.req, resolve));
  }

  putAsset(_meta: AssetMeta, _bytes: Uint8Array, req: string): Promise<Reply> {
    return new Promise((resolve) => this.#pending.set(req, resolve));
  }

  getAsset(): Promise<Blob> {
    return Promise.resolve(new Blob());
  }

  subscribe(onFrame: (frame: RelayFrame) => void): () => void {
    this.#listeners.add(onFrame);
    return () => this.#listeners.delete(onFrame);
  }

  push(frame: RelayFrame): void {
    for (const listener of this.#listeners) {
      listener(frame);
    }
  }

  snapshot(
    generation: number,
    rev: number,
    state: HudState = EMPTY_HUD,
    github: GithubState = { state: "ok" },
    gateway: GatewayView = GATEWAY_OFF,
    more: Pick<SnapshotFrame, "resources" | "callHolds"> = {},
  ): void {
    this.push({
      generation,
      frame: { kind: "event", type: "snapshot", rev, engineVersion: "0.4.0", state, inbox: [], hosts: [], hostCandidates: [], github, gateway, classes: { c1: "haiku", c2: "sonnet", c3: "opus", c4: "fable" }, flows: {}, myDefaults: defaultMyDefaults(), repos: [], strips: {}, itemViews: {}, batchViews: {}, reports: {}, holds: [], ...more },
    });
  }

  status(generation: number, status: EngineStatus): void {
    this.push({ generation, frame: { kind: "engine", ...status } });
  }

  /** Settles the transport's promise only, with no frame: a reply the transport made itself (a refused invoke). */
  resolveOnly(reply: Reply): void {
    if (reply.req !== null) {
      this.#pending.get(reply.req)?.(reply);
    }
  }

  /** Delivers the reply on the channel, as the shell does, and settles the transport's promise. */
  reply(generation: number, reply: Reply): void {
    this.push({ generation, frame: { kind: "event", type: "reply", ...reply } });
    if (reply.req !== null) {
      this.#pending.get(reply.req)?.(reply);
    }
  }
}

const RESTARTING: EngineStatus = { state: "restarting", message: null, stderrTail: [] };

function inboxAdd(req: string): Request {
  return {
    type: "inbox.add",
    req,
    id: "1793354400000-request-a1",
    doc: {
      kind: "request",
      type: "text",
      repo: null,
      text: "Add a duration column",
      attachments: [],
      at: "2026-10-30T10:00:00.000Z",
      doneAt: null,
      note: null,
    },
  };
}

/** Lets every queued promise callback run. */
function flush(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

function track<T>(promise: Promise<T>): { settled: () => boolean; value: Promise<T> } {
  let settled = false;
  const value = promise.finally(() => {
    settled = true;
  });
  return { settled: () => settled, value };
}

describe("createStore", () => {
  test("store getSnapshot is referentially stable without frames", () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);
    const first = store.getSnapshot();
    expect(store.getSnapshot()).toBe(first);
    expect(first).toEqual({
      generation: 0,
      rev: 0,
      snapshot: null,
      snapshotAt: null,
      engine: { state: "starting", message: null, stderrTail: [] },
    });

    transport.snapshot(1, 3);
    const second = store.getSnapshot();
    expect(second).not.toBe(first);
    expect(store.getSnapshot()).toBe(second);
    expect(second).toMatchObject({ generation: 1, rev: 3 });
  });

  test("a snapshot that changes only github reaches the view", () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);
    transport.snapshot(1, 1);
    const limited: GithubState = { state: "limited", resource: "graphql", until: "2026-11-01T10:00:00.000Z" };
    transport.snapshot(1, 2, EMPTY_HUD, limited);
    expect(store.getSnapshot().snapshot?.github).toEqual(limited);
    expect(store.getSnapshot().snapshot?.hosts).toEqual([]);
    expect(store.getSnapshot().snapshot?.hostCandidates).toEqual([]);
  });

  test("the view keeps the engine's version, which About shows", () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);
    transport.snapshot(1, 1);
    expect(store.getSnapshot().snapshot?.engineVersion).toBe("0.4.0");
  });

  test("the view keeps the sweep's resources and the model calls that wait (board 3.13), and leaves them out when the engine does", () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);
    transport.snapshot(1, 1);
    expect(store.getSnapshot().snapshot).not.toHaveProperty("resources");
    expect(store.getSnapshot().snapshot).not.toHaveProperty("callHolds");
    const resources = [{ kind: "unknown" as const, host: "nas" }];
    const callHolds = [{ what: "setup" as const, repo: "acme/demo", host: "nas", reason: "waits for a model place on nas", wait: "callPlace" as const }];
    transport.snapshot(1, 2, EMPTY_HUD, { state: "ok" }, GATEWAY_OFF, { resources, callHolds });
    expect([store.getSnapshot().snapshot?.resources, store.getSnapshot().snapshot?.callHolds]).toEqual([resources, callHolds]);
  });

  test("a snapshot that changes only the gateway reaches the view", () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);
    transport.snapshot(1, 1);
    const listening: GatewayView = { ...GATEWAY_OFF, enabled: true, listening: true };
    transport.snapshot(1, 2, EMPTY_HUD, { state: "ok" }, listening);
    expect(store.getSnapshot().snapshot?.gateway).toEqual(listening);
  });

  test("store notifies its listeners once per frame and stops after unsubscribe", () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);
    let calls = 0;
    const unsubscribe = store.subscribe(() => {
      calls += 1;
    });
    transport.snapshot(1, 1);
    transport.status(1, { state: "ready", message: null, stderrTail: [] });
    expect(calls).toBe(2);
    unsubscribe();
    transport.snapshot(1, 2);
    expect(calls).toBe(2);
  });

  test("store stops listening to the transport on stop: a later frame moves no view", () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);
    let calls = 0;
    store.subscribe(() => {
      calls += 1;
    });
    transport.snapshot(1, 1);
    const last = store.getSnapshot();

    store.stop();
    transport.snapshot(1, 2);
    transport.status(1, { state: "ready", message: null, stderrTail: [] });

    expect(store.getSnapshot()).toBe(last);
    expect(calls).toBe(1);
  });

  test("store send settles only after the rev watermark", async () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);
    transport.snapshot(1, 1);

    const sent = track(store.send(inboxAdd("r1")));
    transport.reply(1, { req: "r1", ok: true, rev: 2 });
    await flush();
    expect(sent.settled()).toBe(false);

    transport.snapshot(1, 2);
    await expect(sent.value).resolves.toMatchObject({ req: "r1", ok: true, rev: 2 });
    expect(store.getSnapshot().rev).toBe(2);
  });

  test("store settles a no-commit reply at once, as its rev is already held", async () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);
    transport.snapshot(1, 4);

    const sent = store.send(inboxAdd("r1"));
    transport.reply(1, { req: "r1", ok: false, rev: 4, error: { code: "exists", message: "taken id" } });
    await expect(sent).resolves.toMatchObject({ ok: false, error: { code: "exists" } });
  });

  test("store resends once after restart with engine_restarted", async () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);
    transport.snapshot(1, 5);

    const sent = track(store.send(inboxAdd("r1")));
    transport.reply(1, { req: "r1", ok: false, rev: 0, error: { code: "engine_restarted", message: "engine exited" } });
    await flush();
    transport.status(2, RESTARTING);
    await flush();
    expect(transport.sent).toHaveLength(1);
    expect(sent.settled()).toBe(false);

    transport.snapshot(2, 1);
    await flush();
    expect(transport.sent).toEqual([inboxAdd("r1"), inboxAdd("r1")]);

    transport.snapshot(2, 2);
    transport.reply(2, { req: "r1", ok: true, rev: 2 });
    await expect(sent.value).resolves.toMatchObject({ ok: true, rev: 2 });
    expect(transport.sent).toHaveLength(2);
  });

  test("store gives up after a second engine_restarted", async () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);
    transport.snapshot(1, 5);

    const sent = store.send(inboxAdd("r1"));
    transport.reply(1, { req: "r1", ok: false, rev: 0, error: { code: "engine_restarted", message: "first" } });
    transport.snapshot(2, 1);
    await flush();
    transport.reply(2, { req: "r1", ok: false, rev: 0, error: { code: "engine_restarted", message: "second" } });
    transport.snapshot(3, 1);

    await expect(sent).resolves.toMatchObject({ ok: false, error: { code: "engine_restarted", message: "second" } });
    expect(transport.sent).toHaveLength(2);
  });

  test("store resets watermark on new generation", async () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);
    transport.snapshot(1, 7);
    expect(store.getSnapshot()).toMatchObject({ generation: 1, rev: 7 });

    transport.status(2, RESTARTING);
    expect(store.getSnapshot()).toMatchObject({ generation: 2, rev: 0, engine: RESTARTING });

    transport.snapshot(2, 1);
    expect(store.getSnapshot()).toMatchObject({ generation: 2, rev: 1 });

    const sent = track(store.send(inboxAdd("r1")));
    transport.reply(2, { req: "r1", ok: true, rev: 2 });
    await flush();
    expect(sent.settled()).toBe(false);
    transport.snapshot(2, 2);
    await expect(sent.value).resolves.toMatchObject({ ok: true, rev: 2 });
  });

  test("store drops frames of an older generation", () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);
    transport.snapshot(2, 1);
    const view = store.getSnapshot();
    transport.snapshot(1, 9);
    transport.status(1, RESTARTING);
    expect(store.getSnapshot()).toBe(view);
  });

  test("store treats a generation's first snapshot as the baseline for an earlier reply", async () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);

    const sent = track(store.send(inboxAdd("r1")));
    transport.reply(1, { req: "r1", ok: true, rev: 12 });
    await flush();
    expect(sent.settled()).toBe(false);

    transport.snapshot(1, 3);
    await expect(sent.value).resolves.toMatchObject({ ok: true, rev: 12 });
  });

  test("store settles a reply on the next generation's baseline when the old one ended first", async () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);
    transport.snapshot(1, 1);

    const sent = track(store.send(inboxAdd("r1")));
    transport.reply(1, { req: "r1", ok: true, rev: 2 });
    transport.status(2, RESTARTING);
    await flush();
    expect(sent.settled()).toBe(false);
    transport.snapshot(2, 1);
    await expect(sent.value).resolves.toMatchObject({ ok: true, rev: 2 });
  });

  test("store notes when the latest snapshot arrived, and keeps it while the engine stops", () => {
    const transport = new ScriptedTransport();
    let clock = Date.parse("2026-10-28T10:07:00.000Z");
    const store = createStore(transport, { now: () => clock });

    transport.snapshot(1, 1);
    expect(store.getSnapshot().snapshotAt).toBe(Date.parse("2026-10-28T10:07:00.000Z"));
    clock += 5 * 60_000;
    transport.status(1, { state: "stopped", message: "link lost", stderrTail: [] });
    expect(store.getSnapshot().snapshotAt).toBe(Date.parse("2026-10-28T10:07:00.000Z"));

    transport.snapshot(1, 1);
    expect(store.getSnapshot().snapshotAt, "a stale snapshot is not taken").toBe(Date.parse("2026-10-28T10:07:00.000Z"));
    transport.snapshot(1, 2);
    expect(store.getSnapshot().snapshotAt).toBe(Date.parse("2026-10-28T10:12:00.000Z"));
  });

  test("store queues the transitions of each snapshot until drained", () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);
    const item = {
      n: 101,
      repo: "acme/demo",
      title: "Add the export button",
      type: "Feature",
      source: "board",
      class: "todo" as const,
      tier: "c2/high" as const,
      track: "standard",
      tldr: "",
      worker: null,
      pr: null,
      history: {},
    };
    transport.snapshot(1, 1, { workspace: workspaceOfBatch(null), items: { "acme-demo-101": item }, questions: {} });
    expect(store.drainEvents()).toEqual([]);

    transport.snapshot(1, 2, { workspace: workspaceOfBatch(null), items: { "acme-demo-101": { ...item, class: "done" } }, questions: {} });
    expect(store.drainEvents()).toEqual([{ kind: "cell-flipped", itemId: "acme-demo-101", word: "MERGED" }]);
    expect(store.drainEvents()).toEqual([]);
  });

  test("store queues went-offline when the engine stops under a going run, once", () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);
    const working = loadFixture("working").hud;
    transport.status(1, { state: "ready", message: null, stderrTail: [] });
    transport.snapshot(1, 1, working);
    expect(store.drainEvents()).toEqual([]);

    transport.status(1, { state: "stopped", message: "link lost", stderrTail: [] });
    transport.status(1, { state: "stopped", message: "still lost", stderrTail: [] });
    expect(store.drainEvents()).toEqual([{ kind: "went-offline" }]);
  });

  test("a transport failure rejects the send", async () => {
    const transport = new ScriptedTransport();
    transport.send = () => Promise.reject(new Error("ipc down"));
    const store = createStore(transport);
    await expect(store.send(inboxAdd("r1"))).rejects.toThrow("ipc down");
  });

  test("a send during a FixtureTransport restart is resent once and lands as one doc", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const sends: Request[] = [];
    const send = transport.send.bind(transport);
    transport.send = (request) => {
      sends.push(request);
      return send(request);
    };
    const store = createStore(transport);

    const sent = store.send(inboxAdd("r1"));
    transport.restart();
    const reply = await sent;

    expect(reply).toMatchObject({ req: "r1", ok: true, rev: 2 });
    expect(sends).toHaveLength(2);
    const view = store.getSnapshot();
    expect(view).toMatchObject({ generation: 2, rev: 2 });
    expect(view.snapshot?.inbox.filter((entry) => entry.id === "1793354400000-request-a1")).toHaveLength(1);
  });

  test("store resends a send refused on the invoke path during a restart", async () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);
    transport.snapshot(1, 1);
    transport.status(2, RESTARTING);

    const sent = track(store.send(inboxAdd("r1")));
    transport.resolveOnly({ req: "r1", ok: false, rev: 0, error: { code: "engine_restarted", message: "not running" } });
    await flush();
    expect(transport.sent).toHaveLength(1);

    transport.snapshot(2, 1);
    await flush();
    expect(transport.sent).toEqual([inboxAdd("r1"), inboxAdd("r1")]);

    transport.snapshot(2, 2);
    transport.reply(2, { req: "r1", ok: true, rev: 2 });
    await expect(sent.value).resolves.toMatchObject({ ok: true, rev: 2 });
  });

  test("store waits for the next generation after an invoke refusal while baselined", async () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);
    transport.snapshot(1, 1);

    store.send(inboxAdd("r1")).catch(() => {});
    transport.resolveOnly({ req: "r1", ok: false, rev: 0, error: { code: "engine_restarted", message: "not running" } });
    await flush();
    transport.snapshot(1, 2);
    await flush();
    expect(transport.sent).toHaveLength(1);

    transport.snapshot(2, 1);
    await flush();
    expect(transport.sent).toHaveLength(2);
  });

  test("send while stopped rejects without calling the transport", async () => {
    for (const state of ["stopped", "out-of-date"] as const) {
      const transport = new ScriptedTransport();
      const store = createStore(transport);
      transport.snapshot(1, 1);
      transport.status(1, { state, message: null, stderrTail: [] });

      const sent = store.send(inboxAdd("r1"));

      await expect(sent).rejects.toMatchObject({ name: "EngineUnavailableError", state });
      expect(transport.sent).toHaveLength(0);
    }
  });

  test("pending send rejects when the engine stops", async () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);
    transport.snapshot(1, 1);

    const sent = store.send(inboxAdd("r1"));
    transport.status(1, { state: "stopped", message: "No such file or directory", stderrTail: [] });

    await expect(sent).rejects.toBeInstanceOf(EngineUnavailableError);
    await expect(sent).rejects.toMatchObject({ state: "stopped" });
  });

  test("send waiting for resend rejects on out-of-date", async () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);
    transport.snapshot(1, 1);

    const sent = store.send(inboxAdd("r1"));
    transport.reply(1, { req: "r1", ok: false, rev: 0, error: { code: "engine_restarted", message: "engine exited" } });
    await flush();
    transport.status(2, { state: "out-of-date", message: "protocol 2", stderrTail: [] });

    await expect(sent).rejects.toMatchObject({ name: "EngineUnavailableError", state: "out-of-date" });
    transport.snapshot(2, 1);
    await flush();
    expect(transport.sent).toHaveLength(1);
  });

  test("a restarting or starting engine leaves pending sends waiting", async () => {
    const transport = new ScriptedTransport();
    const store = createStore(transport);
    transport.snapshot(1, 1);

    const sent = track(store.send(inboxAdd("r1")));
    transport.status(1, { state: "starting", message: null, stderrTail: [] });
    transport.status(2, RESTARTING);
    await flush();
    expect(sent.settled()).toBe(false);
  });
});
