import cloneFolderCases from "../../../fixtures/clone-folder-cases.json" with { type: "json" };
import claudeWaits from "../../../fixtures/samples/tool-action-claude-waits.json" with { type: "json" };
import { describe, expect, test } from "vitest";
import mergeCases from "../../../fixtures/merge-cases.json";
import type { DeviceView } from "../protocol/generated/DeviceView";
import type { HostSettings } from "../protocol/generated/HostSettings";
import type { HostTestResult } from "../protocol/generated/HostTestResult";
import type { HudState } from "../protocol/generated/HudState";
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { RelayFrame } from "../protocol/generated/RelayFrame";
import type { RepoSetup } from "../protocol/generated/RepoSetup";
import type { Reply } from "../protocol/generated/Reply";
import type { Request } from "../protocol/generated/Request";
import type { SnapshotFrame } from "../protocol/generated/SnapshotFrame";
import type { StartRow } from "../protocol/generated/StartRow";
import { PROTOCOL_VERSION } from "../protocol/version";
import { LOCAL_HOST } from "./localHost";
import type { HostView } from "../protocol/generated/HostView";
import { FIXTURE_DEVICE_NAME, FIXTURE_NAMES, FIXTURE_PAIRING_CODE, FixturePairing, FixtureTransport, fakeCloneFolder, GATEWAY_OFF, loadFixture } from "./fixture";
import { NOT_A_CODE, pairRefusalText } from "../model/pairing";
import { emptyLayer } from "../model/flowLayers";
import { defaultMyDefaults, defaultRepoFlows, flowCase } from "./fixtureViews";

/** A workspace with no batch, no Item, no Question and no inbox doc. */
const EMPTY = { now: "2026-10-30T10:00:00.000Z", hud: { workspace: { batches: {}, looseBeganAt: null, paused: null }, items: {}, questions: {} }, inbox: [] };

const request: InboxDoc = {
  kind: "request",
  type: "text",
  repo: null,
  text: "Add a duration column",
  attachments: [],
  at: "2026-10-30T10:00:00.000Z",
  doneAt: null,
  note: null,
};

function inboxAdd(req: string, id = "1793354400000-request-a1", doc: InboxDoc = request): Request {
  return { type: "inbox.add", req, id, doc };
}

function recorder(transport: FixtureTransport): RelayFrame[] {
  const frames: RelayFrame[] = [];
  transport.subscribe((frame) => frames.push(frame));
  return frames;
}

function snapshotsOf(frames: RelayFrame[]): SnapshotFrame[] {
  return frames.flatMap((frame) =>
    frame.frame.kind === "event" && frame.frame.type === "snapshot" ? [frame.frame] : [],
  );
}

function lastSnapshot(frames: RelayFrame[]): SnapshotFrame {
  const snapshot = snapshotsOf(frames).at(-1);
  if (!snapshot) {
    throw new Error("no snapshot frame");
  }
  return snapshot;
}

describe("loadFixture", () => {
  test.each(FIXTURE_NAMES)("loads %s, pinned to its now", (name) => {
    const fixture = loadFixture(name);
    expect(fixture.now).toBe("2026-10-30T10:00:00.000Z");
    expect(fixture.hud).toHaveProperty("items");
  });
});

describe("FixtureTransport", () => {
  test("a snapshot carries the step strips the fixture gives, none otherwise", () => {
    expect(lastSnapshot(recorder(new FixtureTransport(loadFixture("working")))).strips).toEqual({});
    const parity = lastSnapshot(recorder(new FixtureTransport(loadFixture("parity")))).strips;
    expect(Object.keys(parity)).toContain("acme-demo-12");
    expect(parity["acme-demo-12"]?.current?.step).toBe("implement");
  });

  test("a snapshot carries the sweep's resources and the model calls that wait only when given (board 3.13)", () => {
    const working = lastSnapshot(recorder(new FixtureTransport(loadFixture("working"))));
    expect([working.resources, working.callHolds]).toEqual([undefined, undefined]);
    const transport = new FixtureTransport(loadFixture("parity"));
    const frames = recorder(transport);
    expect(lastSnapshot(frames).resources?.map((machine) => [machine.kind, machine.host])).toEqual([
      ["known", "This machine"],
      ["known", "build-box"],
      ["unknown", "nas"],
    ]);
    const hold = { what: "setup", repo: "acme/demo", host: "build-box", reason: "waits for a model place on build-box", wait: "callPlace" } as const;
    transport.setCallHolds([hold]);
    transport.setResources(null);
    expect([lastSnapshot(frames).callHolds, lastSnapshot(frames).resources]).toEqual([[hold], undefined]);
  });

  test("fixture transport snapshots carry the local host and github ok", () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const snapshot = lastSnapshot(recorder(transport));
    expect(snapshot.hosts.map(({ name, kind, state }) => ({ name, kind, state }))).toEqual([
      { name: "This machine", kind: { type: "local" }, state: { type: "ok" } },
    ]);
    expect(snapshot.hostCandidates).toEqual([]);
    expect(snapshot.github).toEqual({ state: "ok" });
    expect(snapshot.gateway).toEqual({ enabled: false, port: 18765, listening: false, error: null, pairByItself: true, channel: "loopback", tailscale: { state: { kind: "missing" }, dnsName: null, login: null, tagged: false, serve: { kind: "off" } }, asks: [], devices: [], devicesChangeWhatRuns: false, changes: [] });
  });

  describe("the gateway, as the engine's rules", () => {
    test("gateway.set stores what it carries, the switch too, and one without the switch is refused by name", async () => {
      const transport = new FixtureTransport(loadFixture("working"));
      const frames = recorder(transport);
      const bare = await transport.send({ type: "gateway.set", req: "g1", enabled: true, port: 18765 });
      expect([bare.ok, bare.error]).toEqual([false, { code: "invalid", message: "the fixture has no reply for a gateway.set without pairByItself" }]);

      const set = await transport.send({ type: "gateway.set", req: "g2", enabled: true, port: 18800, pairByItself: false });

      expect(set.ok).toBe(true);
      expect(lastSnapshot(frames).gateway).toMatchObject({ enabled: true, port: 18800, pairByItself: false, listening: false });

      // The section's Apply sends the switch alone: the stored on and port stay, as the engine keeps them.
      const alone = await transport.send({ type: "gateway.set", req: "g3", pairByItself: true });

      expect(alone.ok).toBe(true);
      expect(lastSnapshot(frames).gateway).toMatchObject({ enabled: true, port: 18800, pairByItself: true });
    });

    test("gateway.pair, gateway.answer, remote.on and remote.off answer a driver's reply, and change nothing", async () => {
      const transport = new FixtureTransport(loadFixture("working"));
      const frames = recorder(transport);
      for (const type of ["gateway.pair", "remote.on", "remote.off"] as const) {
        expect((await transport.send({ type, req: `${type}-1` })).error).toEqual({ code: "invalid", message: `the fixture has no reply for ${type}` });
      }
      const code = { code: FIXTURE_PAIRING_CODE, expiresAt: "2026-10-30T10:10:00.000Z", url: `https://desk.tail-example.invalid/#pair=${FIXTURE_PAIRING_CODE}` };
      transport.setReply("gateway.pair", { ok: true, result: code });
      transport.setReply("remote.on", { ok: true });
      expect((await transport.send({ type: "gateway.pair", req: "p1" })).result).toEqual(code);
      expect((await transport.send({ type: "remote.on", req: "r1" })).ok).toBe(true);
      const answer = { type: "gateway.answer", req: "a1", ask: "k1", pair: true } as const;
      expect((await transport.send(answer)).error).toEqual({ code: "invalid", message: "the fixture has no reply for gateway.answer" });
      transport.setReply("gateway.answer", { ok: true }, { ask: "k1", pair: true });
      expect((await transport.send({ ...answer, req: "a2" })).ok).toBe(true);
      expect((await transport.send({ ...answer, req: "a3", pair: false })).ok).toBe(false);
      expect(lastSnapshot(frames).gateway).toEqual(GATEWAY_OFF);
    });

    test("failNext refuses the next request with that code", async () => {
      const transport = new FixtureTransport(loadFixture("working"));
      transport.setReply("gateway.pair", { ok: true, result: { code: FIXTURE_PAIRING_CODE, expiresAt: "2026-10-30T10:10:00.000Z", url: null } });
      transport.failNext("invalid");
      expect((await transport.send({ type: "gateway.pair", req: "p1" })).error?.code).toBe("invalid");
      expect((await transport.send({ type: "gateway.pair", req: "p2" })).ok).toBe(true);
    });

    test("gateway.revoke of an unknown device is not_found", async () => {
      const transport = new FixtureTransport(loadFixture("working"));
      const reply = await transport.send({ type: "gateway.revoke", req: "v1", device: "00000000000000a1" });
      expect(reply.error?.code).toBe("not_found");
    });

    test("gateway.revoke of a seeded device commits the list without it", async () => {
      const phone: DeviceView = { id: "00000000000000a1", name: "Phone", pairedBy: "code", pairedAt: "2026-10-30T09:00:00Z", lastSeenAt: "2026-10-30T09:59:00Z", connected: false };
      const transport = new FixtureTransport(loadFixture("working"), { gateway: { ...GATEWAY_OFF, devices: [phone] } });
      const frames = recorder(transport);
      expect(lastSnapshot(frames).gateway.devices).toEqual([phone]);
      const reply = await transport.send({ type: "gateway.revoke", req: "v1", device: phone.id });
      expect(reply.ok).toBe(true);
      expect(lastSnapshot(frames).gateway.devices).toEqual([]);
    });

    test("the listener's report is a live fact: it publishes, and a settings change starts over", async () => {
      const transport = new FixtureTransport(loadFixture("working"));
      const frames = recorder(transport);
      transport.setGateway({ ...GATEWAY_OFF, enabled: true, listening: true });
      expect(lastSnapshot(frames).gateway).toMatchObject({ enabled: true, listening: true, error: null });
      await transport.send({ type: "gateway.set", req: "g1", enabled: true, port: 18800, pairByItself: true });
      expect(lastSnapshot(frames).gateway).toMatchObject({ enabled: true, port: 18800, listening: false, error: null });
    });

    test("hello of this protocol is ok and of another is refused", async () => {
      const transport = new FixtureTransport(loadFixture("working"));
      expect((await transport.send({ type: "hello", req: "h1", protocol: PROTOCOL_VERSION })).ok).toBe(true);
      expect((await transport.send({ type: "hello", req: "h2", protocol: PROTOCOL_VERSION - 1 })).error?.code).toBe("protocol");
    });
  });

  test("hosts.set keeps a kept host's facts with its new settings, and a new host connects", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const frames = recorder(transport);
    const [local] = lastSnapshot(frames).hosts;
    const settings = { claudePath: "/opt/acme/claude", ghPath: null, cloneRoots: ["/home/reviewer-a/code"], qaAddress: "acme-box.ts.net", agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 };
    const reply = await transport.send({
      type: "hosts.set",
      req: "h1",
      hosts: [
        { name: "globex", kind: { type: "wsl", distro: "globex" }, settings: { claudePath: null, ghPath: null, cloneRoots: [], qaAddress: null, agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 } },
        { name: "This machine", kind: { type: "local" }, settings },
      ],
    });

    expect(reply.ok).toBe(true);
    const [distro, kept] = lastSnapshot(frames).hosts;
    expect([distro?.name, distro?.state, distro?.probe]).toEqual(["globex", { type: "connecting" }, null]);
    // The engine's clone folder follows the new settings (P5-R24): the first clone folder the helper accepts.
    expect(kept).toEqual({ ...local, settings, cloneFolder: "/home/reviewer-a/code" });
  });

  test("the clone folder is the engine's rule, as its golden cases say (final review Minors 3 and 6)", () => {
    for (const { name, home, roots, folder } of cloneFolderCases.cases) {
      expect(fakeCloneFolder(roots, home), name).toBe(folder);
    }
  });

  describe("host.test", () => {
    const NO_SETTINGS = { claudePath: null, ghPath: null, cloneRoots: [], qaAddress: null, agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 };
    const testOf = (alias: string, settings: HostSettings = NO_SETTINGS) =>
      new FixtureTransport(loadFixture("working")).send({ type: "host.test", req: "t1", kind: { type: "ssh", alias }, settings });

    test("a host that answers passes each step, in the engine's order, and no clone folders warn", async () => {
      const reply = await testOf("acme-box");
      expect(reply.ok).toBe(true);
      const { steps, passed } = reply.result as HostTestResult;
      expect(steps.map(({ step }) => step)).toEqual(["reach", "platform", "helper", "clock", "claude", "gh", "logins", "clones"]);
      expect(steps.filter(({ ok }) => !ok).map(({ step, warn }) => [step, warn])).toEqual([["clones", true]]);
      expect(passed).toBe(true);
    });

    test("clone folders find a clone", async () => {
      const reply = await testOf("acme-box", { ...NO_SETTINGS, cloneRoots: ["/home/reviewer-a/code"] });
      expect((reply.result as HostTestResult).steps.every(({ ok }) => ok)).toBe(true);
    });

    test("the alias `down` stops at reach, with ssh's own line, and does not pass", async () => {
      const reply = await testOf("down");
      expect(reply.ok).toBe(true);
      expect(reply.result).toEqual({
        steps: [{ step: "reach", ok: false, warn: false, detail: "ssh: connect to host down port 22: Connection refused" }],
        passed: false,
      });
    });

    test("does not change the rev, and refuses a kind the host list refuses", async () => {
      const transport = new FixtureTransport(loadFixture("working"));
      const frames = recorder(transport);
      const { rev } = lastSnapshot(frames);
      const reply = await transport.send({ type: "host.test", req: "t1", kind: { type: "ssh", alias: "acme-box" }, settings: NO_SETTINGS });
      expect(reply.rev).toBe(rev);
      for (const alias of ["", "-x", "a b"]) {
        const refused = await transport.send({ type: "host.test", req: "t2", kind: { type: "ssh", alias }, settings: NO_SETTINGS });
        expect(refused).toMatchObject({ ok: false, error: { code: "invalid" } });
      }
    });
  });

  test("setGithub and setHostState publish the live facts at a new rev", () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const frames = recorder(transport);
    const rev = lastSnapshot(frames).rev;
    transport.setGithub({ state: "limited", resource: "graphql", until: "2026-10-30T10:30:00.000Z" });
    transport.setHostState("This machine", { type: "unreachable", since: "2026-10-30T09:55:00.000Z", reason: "the helper exited" });
    transport.setHostState("nobody", { type: "ok" });

    const snapshot = lastSnapshot(frames);
    expect([snapshot.rev, snapshot.github.state, snapshot.hosts[0]?.state.type]).toEqual([rev + 2, "limited", "unreachable"]);
  });

  test("setHosts publishes the hosts as the engine shows them, at a new rev", () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const frames = recorder(transport);
    const before = lastSnapshot(frames);
    const ubuntu = { ...before.hosts[0]!, name: "Ubuntu", kind: { type: "wsl" as const, distro: "Ubuntu" } };
    transport.setHosts([before.hosts[0]!, ubuntu]);

    const snapshot = lastSnapshot(frames);
    expect([snapshot.rev, snapshot.hosts.map((host) => host.name)]).toEqual([before.rev + 1, ["This machine", "Ubuntu"]]);
  });

  test("setHostCandidates publishes the WSL distros Add may offer, at a new rev, each with the engine's proposal (D3)", () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const frames = recorder(transport);
    const before = lastSnapshot(frames);
    transport.setHostCandidates([
      { distro: "Ubuntu-24.04", hasClaude: true },
      { distro: "Debian", hasClaude: false },
    ]);

    const snapshot = lastSnapshot(frames);
    expect([snapshot.rev, snapshot.hostCandidates]).toEqual([
      before.rev + 1,
      [
        { distro: "Ubuntu-24.04", hasClaude: true, proposed: true },
        { distro: "Debian", hasClaude: false, proposed: false },
      ],
    ]);
  });

  test("the snapshot carries the engine's mayContinue (Ruling P5-C6) and, on the desktop only, the ssh aliases (D15)", () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const frames = recorder(transport);
    expect(lastSnapshot(frames).firstLaunch).toEqual({ mayContinue: true, why: [], clonesOn: "This machine" });
    expect(lastSnapshot(frames).sshAliases).toBeUndefined();
    transport.setSshAliases(["build-box"]);
    expect(lastSnapshot(frames).sshAliases).toEqual(["build-box"]);
    transport.setHosts([{ ...LOCAL_HOST, probe: { ...LOCAL_HOST.probe!, claude: null } }]);
    expect(lastSnapshot(frames).firstLaunch).toMatchObject({ mayContinue: false, why: ["One agent tool and one code host are needed."] });
    const remote = new FixtureTransport(loadFixture("working"), { device: "d1" });
    const remoteFrames = recorder(remote);
    remote.setSshAliases(["build-box"]);
    expect(lastSnapshot(remoteFrames).sshAliases).toBeUndefined();
  });

  test("hosts.set refuses an untick of a WSL or SSH machine (D4)", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const wsl = { name: "Ubuntu", kind: { type: "wsl", distro: "Ubuntu" } as const, settings: { ...LOCAL_HOST.settings, agents: false } };
    const local = { name: LOCAL_HOST.name, kind: LOCAL_HOST.kind, settings: LOCAL_HOST.settings };
    const reply = await transport.send({ type: "hosts.set", req: "r1", hosts: [local, wsl] });
    expect(reply).toMatchObject({ ok: false, error: { code: "invalid", message: "untick removes Ubuntu" } });
  });

  test("setHostAwaited publishes whether the Run waits for a host, at a new rev", () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const frames = recorder(transport);
    const rev = lastSnapshot(frames).rev;
    transport.setHostAwaited("This machine", true);
    transport.setHostAwaited("nobody", true);

    expect([lastSnapshot(frames).rev, lastSnapshot(frames).hosts[0]?.awaited]).toEqual([rev + 1, true]);
    transport.setHostAwaited("This machine", false);
    expect(lastSnapshot(frames).hosts[0]?.awaited).toBe(false);
  });

  test("fixture applies every merge case", () => {
    expect(mergeCases.length).toBeGreaterThanOrEqual(5);
    for (const mergeCase of mergeCases) {
      const transport = new FixtureTransport({
        ...structuredClone(EMPTY),
        hud: mergeCase.target as unknown as HudState,
      });
      const frames = recorder(transport);
      transport.apply(mergeCase.patch);
      expect(lastSnapshot(frames).state, mergeCase.name).toEqual(mergeCase.expected);
    }
  });

  test("fixture inbox.add emits snapshot before reply with rev+1", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const frames = recorder(transport);
    const before = lastSnapshot(frames).rev;
    const order: string[] = [];
    transport.subscribe((frame) => {
      if (frame.frame.kind === "event") {
        order.push(frame.frame.type);
      }
    });
    order.length = 0; // drop the snapshot a new subscriber is given

    const reply = await transport.send(inboxAdd("r1")).then((value) => {
      order.push("resolved");
      return value;
    });

    expect(reply).toMatchObject({ req: "r1", ok: true, rev: before + 1 });
    expect(order).toEqual(["snapshot", "reply", "resolved"]);
    const after = lastSnapshot(frames);
    expect(after.rev).toBe(before + 1);
    expect(after.inbox.map((entry) => entry.id)).toContain("1793354400000-request-a1");
  });

  // D6: the fake engine takes the workspace's Pause and Resume at once, so the HUD can be driven (P3 Task 5 is the engine's).
  test("a pause command pauses the workspace and a resume command clears it, each taken at once", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const frames = recorder(transport);
    const command = (type: "pause" | "resume", at: string): InboxDoc => ({ kind: "command", type, item: null, at, doneAt: null, note: null });

    expect(await transport.send(inboxAdd("p1", "1793354400000-command-p1", command("pause", "2026-10-30T10:00:00.000Z")))).toMatchObject({ ok: true });
    const paused = lastSnapshot(frames);
    expect(paused.state.workspace.paused).toEqual({ at: "2026-10-30T10:00:00.000Z" });
    expect(paused.inbox.find((entry) => entry.id === "1793354400000-command-p1")).toMatchObject({ doneAt: "2026-10-30T10:00:00.000Z", note: null });

    expect(await transport.send(inboxAdd("p2", "1793354400001-command-p2", command("resume", "2026-10-30T10:00:01.000Z")))).toMatchObject({ ok: true });
    expect(lastSnapshot(frames).state.workspace.paused).toBeNull();
  });

  test("the paused fixture is the working state, paused", () => {
    expect(loadFixture("paused").hud.workspace.paused).toEqual({ at: "2026-10-30T09:55:00.000Z" });
    expect(FIXTURE_NAMES).toContain("paused");
  });

  test("the same inbox.add twice is one doc and two ok replies", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const frames = recorder(transport);
    const rev = lastSnapshot(frames).rev;

    const first = await transport.send(inboxAdd("r1"));
    const second = await transport.send(inboxAdd("r2"));

    expect(first).toMatchObject({ ok: true, rev: rev + 1 });
    expect(second).toMatchObject({ ok: true, rev: rev + 1 });
    expect(snapshotsOf(frames)).toHaveLength(2);
    const ids = lastSnapshot(frames).inbox.filter((entry) => entry.id === "1793354400000-request-a1");
    expect(ids).toHaveLength(1);
  });

  test("an inbox.add of a taken id with other content is refused with exists", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    await transport.send(inboxAdd("r1"));
    const other = await transport.send(inboxAdd("r2", "1793354400000-request-a1", { ...request, text: "other" }));
    expect(other).toMatchObject({ ok: false, error: { code: "exists" } });
  });



  test("a clarify answer sent again is the same doc, and clarify false is no clarify", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const answer: InboxDoc = {
      kind: "answer",
      question: "acme-demo-101-1",
      questionAskedAt: "2026-10-28T09:30:00Z",
      answer: "",
      attachments: [],
      at: "2026-10-30T10:00:00.000Z",
      doneAt: null,
      note: null,
    };
    const id = "1793354400000-answer-a1";

    expect(await transport.send(inboxAdd("r1", id, { ...answer, clarify: true }))).toMatchObject({ ok: true });
    expect(await transport.send(inboxAdd("r2", id, { ...answer, clarify: true }))).toMatchObject({ ok: true });
    expect(await transport.send(inboxAdd("r3", id, answer))).toMatchObject({ ok: false, error: { code: "exists" } });
    const plain = "1793354400000-answer-a2";
    expect(await transport.send(inboxAdd("r4", plain, answer))).toMatchObject({ ok: true });
    expect(await transport.send(inboxAdd("r5", plain, { ...answer, clarify: false }))).toMatchObject({ ok: true });
  });

  test("a repoSettings doc is taken at once", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const frames = recorder(transport);
    const doc: InboxDoc = {
      kind: "repoSettings",
      repo: "acme/demo",
      workerCeiling: "c2/high",
      at: "2026-11-07T10:00:00.000Z",
      doneAt: null,
      note: null,
    };

    const reply = await transport.send(inboxAdd("r1", "1793354400000-repo-settings-a1", doc));

    expect(reply).toMatchObject({ ok: true });
    const taken = lastSnapshot(frames).inbox.find((entry) => entry.id === "1793354400000-repo-settings-a1");
    expect(taken).toMatchObject({ kind: "repoSettings", workerCeiling: "c2/high", note: null });
    expect(taken?.doneAt).not.toBeNull();
    const bad = await transport.send(inboxAdd("r2", "1793354400000-repo-settings-a2", { ...doc, repo: "demo" }));
    expect(bad).toMatchObject({ ok: false, error: { code: "invalid", message: "not a repository: demo" } });
  });

  // The fake's clock stands still at `now`, so it stamps each doc it takes 1 ms after the one before: the doc sent last
  // is the newest, as on the engine (whose own stamping rule, `take_time`, its tests pin).
  test("each doc the fake takes is stamped after the one it took before", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const frames = recorder(transport);
    const ahead: InboxDoc = { kind: "repoSettings", repo: "acme/demo", workerCeiling: "c2/high", at: "2026-11-07T10:01:00.000Z", doneAt: null, note: null };
    const behind: InboxDoc = { ...ahead, workerCeiling: "c2/medium", at: "2026-11-07T10:00:00.000Z" };

    expect(await transport.send(inboxAdd("r1", "1793354460000-repoSettings-a", ahead))).toMatchObject({ ok: true });
    expect(await transport.send(inboxAdd("r2", "1793354400000-repoSettings-b", behind))).toMatchObject({ ok: true });

    const doneAt = (id: string) => Date.parse(lastSnapshot(frames).inbox.find((entry) => entry.id === id)?.doneAt ?? "");
    expect(doneAt("1793354460000-repoSettings-a")).toBeGreaterThanOrEqual(Date.parse(transport.now));
    expect(doneAt("1793354400000-repoSettings-b")).toBe(doneAt("1793354460000-repoSettings-a") + 1);
  });



  test("inbox.withdraw deletes an undone doc and refuses a taken or missing one", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    await transport.send(inboxAdd("r1"));
    expect(await transport.send({ type: "inbox.withdraw", req: "w1", id: "1793354400000-request-a1" })).toMatchObject({
      ok: true,
    });
    expect(await transport.send({ type: "inbox.withdraw", req: "w2", id: "nope" })).toMatchObject({
      ok: false,
      error: { code: "not_found" },
    });
    const taken = new FixtureTransport({
      ...structuredClone(EMPTY),
      inbox: [{ id: "1793354400000-settings-a1", kind: "settings", at: "x", doneAt: "y", note: null }],
    });
    expect(await taken.send({ type: "inbox.withdraw", req: "w3", id: "1793354400000-settings-a1" })).toMatchObject({
      ok: false,
      error: { code: "taken" },
    });
  });

  test("a new subscriber gets the engine status, then the current snapshot", () => {
    const status = { state: "ready" as const, message: null, stderrTail: [] };
    const transport = new FixtureTransport(loadFixture("working"), { status });
    const frames = recorder(transport);
    expect(frames.map((frame) => frame.frame.kind)).toEqual(["engine", "event"]);
    expect(frames[0]).toEqual({ generation: 1, frame: { kind: "engine", ...status } });
    expect(lastSnapshot(frames).rev).toBe(1);
  });

  test("restart fails the pending sends with engine_restarted and starts a new generation at rev 1", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const frames = recorder(transport);
    await transport.send(inboxAdd("r0", "1793354400000-request-a0"));

    const pending = transport.send(inboxAdd("r1"));
    transport.restart();
    const reply: Reply = await pending;

    expect(reply).toMatchObject({ req: "r1", ok: false, error: { code: "engine_restarted" } });
    expect(transport.generation).toBe(2);
    const fresh = frames.at(-1);
    expect(fresh?.generation).toBe(2);
    expect(lastSnapshot(frames).rev).toBe(1);
    const ids = lastSnapshot(frames).inbox.map((entry) => entry.id);
    expect(ids).toContain("1793354400000-request-a0");
    expect(ids).not.toContain("1793354400000-request-a1");
  });

  test("an asset round-trips with a non-ASCII name and commits once", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const frames = recorder(transport);
    const rev = lastSnapshot(frames).rev;
    const bytes = new Uint8Array([0, 1, 2, 255]);

    const put = await transport.putAsset({ id: "a1.png", name: "schéma 🚀.png", contentType: "image/png" }, bytes, "p1");
    expect(put).toMatchObject({
      req: "p1",
      ok: true,
      rev: rev + 1,
      result: { id: "a1.png", name: "schéma 🚀.png", contentType: "image/png", sizeBytes: 4 },
    });

    const blob = await transport.getAsset("a1.png");
    expect(blob.type).toBe("image/png");
    expect(new Uint8Array(await blob.arrayBuffer())).toEqual(bytes);
    await expect(transport.getAsset("missing")).rejects.toThrow(/not_found/);
  });

  test("a permission's notify title is its reason, else the tool and command, as the engine's", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const frames = recorder(transport);
    const permission = (reason: string | null) => ({
      kind: "permission", item: null, agent: "gh-9", tool: "Bash", command: "rm -rf build",
      cwd: "/repo", reason, addDir: null, askedAt: "2026-10-30T10:00:00.000Z",
    });
    await transport.send({ type: "dev.apply", req: "d1", patch: { questions: { "run-8": permission("Clean the build") } } });
    await transport.send({ type: "dev.apply", req: "d2", patch: { questions: { "run-9": permission(null) } } });
    const titles = frames.flatMap((frame) => (frame.frame.kind === "event" && frame.frame.type === "notify" ? [frame.frame.title] : []));
    expect(titles).toEqual(["Clean the build", "Bash: rm -rf build"]);
  });

  test("dev.apply merges a patch and raises a notify for each new question", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const frames = recorder(transport);
    const reply = await transport.send({
      type: "dev.apply",
      req: "d1",
      patch: { questions: { "run-9": { kind: "text", item: null, question: "Which repo?", recommended: null, evidence: "", options: [], draft: null, askedAt: "2026-10-30T10:00:00.000Z" } } },
    });
    expect(reply.ok).toBe(true);
    const kinds = frames.slice(-3).map((frame) => (frame.frame.kind === "event" ? frame.frame.type : "engine"));
    expect(kinds).toEqual(["snapshot", "reply", "notify"]);
    expect(frames.at(-1)?.frame).toEqual({ kind: "event", type: "notify", question: "run-9", title: "Which repo?" });
  });

  test("take puts docs in the inbox as the engine took them, note and all, and publishes them", () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const frames = recorder(transport);
    const refused: InboxEntry = {
      id: "1793352840000-answer-refused",
      kind: "answer",
      question: "repo-acme-demo-1",
      questionAskedAt: "2026-10-30T09:50:00.000Z",
      answer: "the front-end team",
      attachments: [],
      at: "2026-10-30T09:51:00.000Z",
      doneAt: "2026-10-30T09:51:01.000Z",
      note: "not a GitHub login",
    };

    transport.take([refused]);

    expect(lastSnapshot(frames).inbox.find(({ id }) => id === refused.id)).toEqual(refused);
  });
});

// User-flow P1 Task 6: the profiles are gone; the fake engine shows each connected repository with its Setup.
describe("FixtureTransport repos", () => {
  test("each connected repository is listed with its state and the defaults under its confirmed proposal", () => {
    const fixture = structuredClone(EMPTY);
    const hud: HudState = {
      ...fixture.hud,
      repos: {
        "acme/demo": { state: "confirmed", proposal: null, connectedAt: "2026-10-30T09:00:00Z" },
        "acme/api": {
          state: "confirmed",
          connectedAt: "2026-10-30T09:00:00Z",
          proposal: {
            setup: { prTemplate: ".github/pr.md", checks: [["npm", "test"]] } as unknown as RepoSetup,
            sources: { checks: { kind: "found", file: "package.json" } },
            noTests: false,
          },
        },
      },
    };
    const frames = recorder(new FixtureTransport({ ...fixture, hud }));

    const repos = lastSnapshot(frames).repos;

    expect(repos.map(({ repo, state }) => [repo, state])).toEqual([
      ["acme/demo", "confirmed"],
      ["acme/api", "confirmed"],
    ]);
    const [demo, api] = repos;
    expect(demo!.setup.prTemplate).toEqual({ value: null, source: { kind: "default" } });
    expect(api!.setup.prTemplate).toEqual({ value: ".github/pr.md", source: { kind: "proposed" } });
    expect(api!.setup.checks.source).toEqual({ kind: "found", file: "package.json" });
    expect(api!.setup.reviewers).toEqual({ value: { kind: "codeowners" }, source: { kind: "default" } });

    // The engine's `setup_of`: a proposal not confirmed sets nothing.
    const waiting = structuredClone(hud);
    waiting.repos!["acme/api"]!.state = "proposed";
    const proposed = lastSnapshot(recorder(new FixtureTransport({ ...fixture, hud: waiting }))).repos[1]!;
    expect([proposed.state, proposed.setup.prTemplate]).toEqual(["proposed", { value: null, source: { kind: "default" } }]);
  });
});

describe("FixturePairing, the pair screen on a fixture page", () => {
  test("waits for a code, says why a text is no code or not the one, and links on the fake engine's code", () => {
    const pairing = new FixturePairing();
    let changes = 0;
    pairing.subscribePairing(() => (changes += 1));
    expect(pairing.pairingView()).toEqual({ kind: "pairing", sending: false, problem: null });

    pairing.pair("ABC");
    expect(pairing.pairingView()).toEqual({ kind: "pairing", sending: false, problem: NOT_A_CODE });
    pairing.pair("ZZZZ 2345");
    expect(pairing.pairingView()).toEqual({ kind: "pairing", sending: false, problem: pairRefusalText("wrong") });
    pairing.pair("abcd-2345");
    expect(pairing.pairingView()).toEqual({ kind: "linked" });
    expect(changes).toBe(3);
  });

  test("starts out of date for `?pair=out-of-date`, the page the gateway closed for another protocol", () => {
    expect(new FixturePairing({ outOfDate: true }).pairingView()).toEqual({ kind: "out-of-date" });
    expect(new FixturePairing({ outOfDate: false }).pairingView()).toEqual({ kind: "pairing", sending: false, problem: null });
  });

  test("starts on the code of the address for `?pair=scanned`; Pair makes the ask, which waits for PAIR; Try again after an end shows the field", () => {
    const pairing = new FixturePairing({ scanned: true });
    expect(pairing.pairingView()).toEqual({ kind: "scanned", sending: false, problem: null });
    pairing.pairScanned();
    expect(pairing.pairingView()).toEqual({ kind: "asked", name: FIXTURE_DEVICE_NAME });
    pairing.show({ kind: "ended", problem: pairRefusalText("denied") });
    pairing.tryAgain();
    expect(pairing.pairingView()).toEqual({ kind: "pairing", sending: false, problem: null });
  });

  test("a remote fixture page that skips the pair screen starts linked", () => {
    expect(new FixturePairing({ linked: true }).pairingView()).toEqual({ kind: "linked" });
  });

  test("forget() shows the code form with no problem, as a sign-out; the code links again", () => {
    const pairing = new FixturePairing({ linked: true });
    let changes = 0;
    pairing.subscribePairing(() => (changes += 1));

    pairing.forget();

    expect(pairing.pairingView()).toEqual({ kind: "pairing", sending: false, problem: null });
    expect(changes).toBe(1);
    pairing.pair(FIXTURE_PAIRING_CODE);
    expect(pairing.pairingView()).toEqual({ kind: "linked" });
  });
});

// User-flow P6 Task 1 (finding S-U1, Ruling P5-R43): the fake engine restates no flow rule. Its snapshot shows the
// engine's own views (`fixtures/flow-views.json`, which the engine's test holds equal), and the flow requests answer
// only what a driver set; the engine's tests pin each rule (`flow::verdicts`, `flow::refusal`, `flow_file`,
// `flow_history`, `prompt::view`, the settings refusals).
describe("FixtureTransport flows: the engine's views and the replies a driver sets", () => {
  test("the_fixture_restates_no_rule", () => {
    const sources = import.meta.glob(["./*.ts", "!./*.test.ts"], { query: "?raw", import: "default", eager: true }) as Record<string, string>;
    expect(Object.keys(sources)).toContain("./fixture.ts");
    for (const [path, text] of Object.entries(sources)) {
      // No module that restates an engine rule: the three the fake had (P5-R43) are gone, and none may come back.
      expect(text, path).not.toMatch(/from "\.\/(flowRules|flowFileFake|settingsRules)"/);
      // No rule of the flows defined here: the preview's verdicts, the refusals of a flows doc, the layering of `flow_of`.
      expect(text, path).not.toMatch(/function (previewOf|flowsRefusal|remoteFlowsRefusal|resolveAll|flowVersions|compareWithDefault|importOf|restoreOf|promptOf|settingsRefusal|repoSetupRefusal|shownAllowList)\b/);
      expect(text, path).not.toMatch(/\b(resolveFlow|resolveAll|layersOf|layersBelow|belowOf|viewOfFlow)\(/);
    }
  });

  test("a_request_with_no_canned_reply_is_refused_by_name", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const requests: Request[] = [
      { type: "flow.preview", req: "a", repo: "acme/demo", flow: "feature", ref: "#102" },
      { type: "flows.history", req: "b", repo: "acme/demo" },
      { type: "flows.compare", req: "c", repo: "acme/demo", flow: "feature" },
      { type: "flows.export", req: "d", repo: "acme/demo", flow: null },
      { type: "flows.import", req: "e", repo: "acme/demo", text: "{}" },
      { type: "flows.restore", req: "f", repo: "acme/demo", version: "1-flows-demo" },
      { type: "flows.save", req: "g", repo: "acme/demo" },
      { type: "prompt.get", req: "h", repo: "acme/demo", flow: "feature", step: "implement", which: "main" },
    ];
    const before = transport.inbox();
    for (const request of requests) {
      expect(await transport.send(request), request.type).toMatchObject({ ok: false, rev: 1, error: { code: "invalid", message: `the fixture has no reply for ${request.type}` } });
    }
    expect(transport.inbox()).toEqual(before);
  });

  test("a set reply answers each request of its kind; the newest that matches wins, and nothing commits", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const implement = { editable: "Implement it.", frame: "{editable}", source: "default" };
    const review = { editable: "Review it.", frame: "{editable}", source: "setHere" };
    transport.setReply("prompt.get", { ok: true, result: implement });
    transport.setReply("prompt.get", { ok: true, result: review }, { step: "review" });
    transport.setReply("flows.history", { ok: false, error: { code: "not_found", message: "no such repository" } });
    const get = (step: string) => transport.send({ type: "prompt.get", req: step, repo: "acme/demo", flow: "feature", step, which: "main" } as Request);

    expect(await get("implement")).toMatchObject({ ok: true, rev: 1, result: implement });
    expect(await get("review")).toMatchObject({ ok: true, rev: 1, result: review });
    expect(await transport.send({ type: "flows.history", req: "h", repo: "acme/demo" })).toMatchObject({ ok: false, error: { code: "not_found", message: "no such repository" } });
    transport.setFlowsSave({ ok: true, result: { branch: "jarvis/flows-0123456789ab", number: 57, url: "https://github.com/acme/demo/pull/57", held: [] } });
    expect(await transport.send({ type: "flows.save", req: "s", repo: "acme/demo" })).toMatchObject({ ok: true, result: { number: 57 } });
  });

  test("the snapshot shows the engine's default views, or the case of the fixture's docs, for each repository", () => {
    const plain = lastSnapshot(recorder(new FixtureTransport(loadFixture("working"))));
    expect(plain.myDefaults).toEqual(defaultMyDefaults());
    for (const view of Object.values(plain.flows)) {
      expect(view).toEqual(defaultRepoFlows());
    }
    // `parity` holds a `flows` doc of acme/site and a `myDefaults` doc: the engine's views of them.
    const parity = lastSnapshot(recorder(new FixtureTransport(loadFixture("parity"))));
    const views = flowCase("parity");
    expect(parity.flows["acme/site"]).toEqual(views.repos["acme/site"]);
    expect(parity.flows["acme/demo"]).toEqual(views.other);
    expect(parity.myDefaults).toEqual(views.myDefaults);
  });

  test("a docs set with no case of the golden file is an error that names its docs", () => {
    const doc = { id: "1-flows-nowhere", kind: "flows", repo: "acme/demo", layer: { ...emptyLayer(), labelRules: [{ label: "held-by-no-case", flow: "feature" }] }, at: EMPTY.now, doneAt: EMPTY.now, note: null } as InboxEntry;
    expect(() => new FixtureTransport({ ...structuredClone(EMPTY), inbox: [doc] })).toThrow(/no case of fixtures\/flow-views\.json holds the docs 1-flows-nowhere/);
  });

  test("a sent flows doc is listed and changes no view; a driver shows the next view with setFlows, at a new rev", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const frames = recorder(transport);
    const doc: InboxDoc = { kind: "flows", repo: "acme/demo", layer: emptyLayer(), at: EMPTY.now, doneAt: null, note: null };
    expect(await transport.send(inboxAdd("a", "1793354400000-flows-a", doc))).toMatchObject({ ok: true, rev: 2 });
    expect(lastSnapshot(frames).inbox.find((entry) => entry.id === "1793354400000-flows-a")).toMatchObject({ kind: "flows", note: null });
    // The engine would list acme/demo now (a taken doc names it); the fake lists the repositories its views name.
    expect(lastSnapshot(frames).flows["acme/demo"]).toBeUndefined();

    const views = flowCase("parity");
    transport.setFlows({ ...views, repos: { "acme/demo": views.repos["acme/site"]! } });
    expect(lastSnapshot(frames).rev).toBe(3);
    expect(lastSnapshot(frames).flows["acme/demo"]).toEqual(views.repos["acme/site"]);
    expect(lastSnapshot(frames).myDefaults).toEqual(views.myDefaults);
  });

  test("failNext refuses the next request with the engine's words a driver gives", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const doc: InboxDoc = { kind: "flows", repo: "acme/demo", layer: emptyLayer(), at: EMPTY.now, doneAt: null, note: null };
    transport.failNext("invalid", "feature: step 11 Open the PR is Required and cannot be off");
    expect(await transport.send(inboxAdd("a", "1793354400000-flows-a", doc))).toMatchObject({ ok: false, error: { code: "invalid", message: "feature: step 11 Open the PR is Required and cannot be off" } });
    expect(await transport.send(inboxAdd("b", "1793354400000-flows-a", doc))).toMatchObject({ ok: true });
  });
});

describe("a fixture page in the remote role", () => {
  const APPROVAL: InboxDoc = {
    kind: "approval",
    question: "acme-demo-101-5",
    questionAskedAt: "2026-10-28T09:31:00Z",
    decision: "allow",
    at: "2026-10-28T09:35:00Z",
    doneAt: null,
    note: null,
  };

  test("its fake engine marks an approval with the device, as the gateway stamps a remote client's", async () => {
    const remote = new FixtureTransport(loadFixture("working"), { device: "Phone" });
    await remote.send({ type: "inbox.add", req: "r1", id: "a1", doc: APPROVAL });
    expect(remote.inbox().find(({ id }) => id === "a1")).toMatchObject({ kind: "approval", via: "Phone" });
  });

  test("the desktop's marks none", async () => {
    const desktop = new FixtureTransport(loadFixture("working"));
    await desktop.send({ type: "inbox.add", req: "r1", id: "a1", doc: APPROVAL });
    expect(desktop.inbox().find(({ id }) => id === "a1")).not.toHaveProperty("via");
  });
});

test("FixturePairing shows what a dev hook gives it, as the gateway's answers would", () => {
  const pairing = new FixturePairing();
  pairing.show({ kind: "pairing", sending: true, problem: null });
  expect(pairing.pairingView()).toEqual({ kind: "pairing", sending: true, problem: null });
});

describe("Add work on the fake engine (P3 Task 13)", () => {
  const connected = { state: "confirmed" as const, proposal: null, connectedAt: EMPTY.now };
  const withRepo = { ...EMPTY, hud: { ...EMPTY.hud, repos: { "acme/demo": connected } } };
  const list = (repo: string): Request => ({ type: "issues.list", req: "i1", repo, search: null, assignedToMe: false, label: null, milestone: null });

  test("issues.list answers at most 50 of a connected repository's issues, with more; it commits nothing; another repository is refused", async () => {
    const issues = Array.from({ length: 52 }, (_, at) => ({ ref: `acme/demo#${at + 1}`, title: `Issue ${at + 1}`, labels: [], assignee: null }));
    const transport = new FixtureTransport({ ...withRepo, issues: { "acme/demo": issues } });
    const reply = await transport.send(list("ACME/demo"));
    expect(reply.rev).toBe(1);
    expect(reply.result).toMatchObject({ more: true });
    expect((reply.result as { issues: unknown[] }).issues).toHaveLength(50);
    expect(await transport.send(list("acme/other"))).toMatchObject({ ok: false, error: { code: "invalid", message: "not a connected repository: acme/other" } });
  });

  test("an addWork doc is taken at once, a loose Item for each issue; a resend of the same id is the same doc", async () => {
    const transport = new FixtureTransport(withRepo);
    const doc: InboxDoc = { kind: "addWork", refs: ["acme/demo#7"], hold: true, at: EMPTY.now, doneAt: null, note: null };
    expect(await transport.send(inboxAdd("a1", "1793354400000-addWork-a1", doc))).toMatchObject({ ok: true });
    expect(await transport.send(inboxAdd("a2", "1793354400000-addWork-a1", doc))).toMatchObject({ ok: true });
    expect(transport.inbox()).toEqual([expect.objectContaining({ kind: "addWork", items: ["acme-demo-7"], doneAt: EMPTY.now })]);
  });

  test("words for a repository ask a draft; its issueDraft makes the Item the request names", async () => {
    const transport = new FixtureTransport(withRepo);
    const frames = recorder(transport);
    const words: InboxDoc = { ...request, type: "text", repo: "acme/demo", text: "Add a total row\nThe orders list has no total." };
    await transport.send(inboxAdd("r1", "1793354400000-request-w1", words));
    expect(frames.some(({ frame }) => frame.kind === "event" && frame.type === "notify" && frame.question === "1793354400000-request-w1-draft")).toBe(true);
    const answer: InboxDoc = { kind: "issueDraft", request: "1793354400000-request-w1", title: "Add a total row", body: "The orders list has no total.", doneWhen: [], create: true, at: EMPTY.now, doneAt: null, note: null };
    await transport.send(inboxAdd("d1", "1793354400001-issueDraft-d1", answer));
    expect(transport.inbox().find((entry) => entry.kind === "request")).toMatchObject({ item: "acme-demo-1", question: "1793354400000-request-w1-draft" });
  });
});

describe("a start card on the fake engine (P3 Task 15, D14)", () => {
  const item = { n: 102, repo: "acme/demo", title: "Add CSV export", source: "board" as const, class: "todo" as const, worker: null, pr: null, next: "", history: {} };
  const row = (n: number, extra: Partial<StartRow> = {}): StartRow => ({
    item: `acme-demo-${n}`,
    title: `Item ${n}`,
    flow: "feature",
    flows: [["feature", "Feature"]],
    tier: "c2/high",
    host: "This machine",
    size: "one",
    risk: "none",
    questionFirst: false,
    inBatch: null,
    follows: null,
    resumes: false,
    startsNow: false,
    ...extra,
  });
  const card = { kind: "start" as const, batch: null, item: null, rows: [row(102)], note: null, askedAt: EMPTY.now };
  const withCard = { ...EMPTY, hud: { ...EMPTY.hud, items: { "acme-demo-102": item }, questions: { "b2-1": card } } };
  const answer = (rows: { item: string; tier: string | null; host: string | null }[], words = "Start", leftOut?: string[]): InboxDoc =>
    ({ kind: "answer", question: "b2-1", questionAskedAt: EMPTY.now, answer: words, rows, ...(leftOut ? { leftOut } : {}), attachments: [], at: EMPTY.now, doneAt: null, note: null }) as InboxDoc;

  test("a Start is taken at once and its changed rows hold for their Items", async () => {
    const transport = new FixtureTransport(withCard);
    expect(await transport.send(inboxAdd("s1", "1793354400000-answer-s1", answer([{ item: "acme-demo-102", tier: "c3/high", host: null }])))).toMatchObject({ ok: true });
    expect(transport.inbox()).toEqual([expect.objectContaining({ kind: "answer", doneAt: EMPTY.now })]);
    const frames = recorder(transport);
    await transport.send(inboxAdd("s2", "1793354400001-answer-s2", answer([], "Not now")));
    expect(lastSnapshot(frames).state.items["acme-demo-102"]?.startOn).toEqual({ tier: "c3/high", host: null });
  });

  test("a Tier outside the repository's bounds, or a machine without the clone, is invalid; a remote device may send rows", async () => {
    const remote = new FixtureTransport(withCard, { device: "Phone" });
    expect(await remote.send(inboxAdd("s1", "1793354400000-answer-s1", answer([{ item: "acme-demo-102", tier: "c4/high", host: "Build box" }])))).toMatchObject({
      ok: false,
      error: { code: "invalid", message: "acme-demo-102: c4/high is outside acme/demo's models (c1/medium to c3/high)\nacme-demo-102: Build box holds no clone of acme/demo" },
    });
    expect(await remote.send(inboxAdd("s2", "1793354400001-answer-s2", answer([{ item: "acme-demo-102", tier: "c1/medium", host: "This machine" }])))).toMatchObject({ ok: true });
  });

  test("as the engine, only the rows the card lists and the answer keeps are checked and set", async () => {
    const transport = new FixtureTransport(withCard);
    // #103 is on no row of the card; #102 is left out: neither refuses, neither holds.
    const outside = { item: "acme-demo-103", tier: "c4/high", host: null };
    expect(await transport.send(inboxAdd("s1", "1793354400000-answer-s1", answer([{ item: "acme-demo-102", tier: "c4/high", host: null }, outside], "Start", ["acme-demo-102"])))).toMatchObject({ ok: true });
    const frames = recorder(transport);
    await transport.send(inboxAdd("s2", "1793354400001-answer-s2", answer([], "Not now")));
    expect(lastSnapshot(frames).state.items["acme-demo-102"]?.startOn).toBeUndefined();
  });

  test("each row's startsNow is the dispatch's answer: a free place in its batch, no question first, not followed, not elsewhere", async () => {
    const batch = { id: "b2", name: "epic #40", mark: "E40", source: { type: "epic" as const, ref: "acme/demo#40" }, iteration: null, state: "open" as const, agentsAtOnce: 2, newItems: "ask" as const, repos: ["acme/demo"], beganAt: 0 };
    const todo = (n: number, fields: Record<string, unknown> = {}) => [`acme-demo-${n}`, { ...item, n, title: `Item ${n}`, tier: "c2/high", batch: "b2", ...fields }];
    const items = Object.fromEntries([
      // One agent of the batch works already: one place is free.
      todo(101, { class: "in-review", worker: { name: "gh-101", host: "This machine", state: "working" } }),
      todo(102),
      todo(103),
      todo(104),
      todo(105, { class: "in-review" }),
      todo(106, { batch: "b3" }),
    ]);
    const rows = [row(104, { questionFirst: true, startsNow: true }), row(103), row(102), row(105, { follows: 45, startsNow: true }), row(106, { inBatch: "iteration 12", startsNow: true })];
    const state = { ...EMPTY, hud: { ...EMPTY.hud, workspace: { ...EMPTY.hud.workspace, batches: { b2: batch } }, items, questions: { "b2-1": { ...card, batch: "b2", rows } } } };
    const transport = new FixtureTransport(state);
    const frames = recorder(transport);
    await transport.send(inboxAdd("s1", "1793354400000-answer-s1", answer([], "Not now")));

    const shown = lastSnapshot(frames).state.questions["b2-1"];
    // The dispatch's order is the Items' (by id): #102 takes the free place, #103 waits; #104 asks first.
    expect(shown?.kind === "start" ? shown.rows.map((each) => [each.item, each.startsNow]) : null).toEqual([
      ["acme-demo-104", false],
      ["acme-demo-103", false],
      ["acme-demo-102", true],
      ["acme-demo-105", false],
      ["acme-demo-106", false],
    ]);
  });
});

describe("a start card's holds of user-flow P5 on the fake engine (P5-C6, P5-C7)", () => {
  const item = { n: 102, repo: "acme/demo", title: "Add CSV export", source: "board" as const, class: "todo" as const, worker: null, pr: null, next: "", history: {}, tier: "c2/high" as const, batch: "b2" };
  const batch = { id: "b2", name: "epic #40", mark: "E40", source: { type: "epic" as const, ref: "acme/demo#40" }, iteration: null, state: "open" as const, agentsAtOnce: 2, newItems: "ask" as const, repos: ["acme/demo"], beganAt: 0 };
  const startRow: StartRow = { item: "acme-demo-102", title: "Item 102", flow: "feature", flows: [["feature", "Feature"]], tier: "c2/high", host: "This machine", size: "one", risk: "none", questionFirst: false, inBatch: null, follows: null, resumes: false, startsNow: true } as StartRow;
  const state = { ...EMPTY, hud: { ...EMPTY.hud, workspace: { ...EMPTY.hud.workspace, batches: { b2: batch } }, items: { "acme-demo-102": item }, questions: { "b2-1": { kind: "start" as const, batch: "b2", item: null, rows: [startRow], note: null, askedAt: EMPTY.now } } } };
  const waitsOf = (transport: FixtureTransport, frames: ReturnType<typeof recorder>) => {
    const shown = lastSnapshot(frames).state.questions["b2-1"];
    return shown?.kind === "start" ? shown.rows.map((each) => [each.startsNow, each.waits]) : null;
  };

  test("a row on a machine that is not ticked waits unticked", () => {
    const transport = new FixtureTransport(state);
    const frames = recorder(transport);
    transport.setHosts([{ ...LOCAL_HOST, settings: { ...LOCAL_HOST.settings, agents: false } }]);
    expect(waitsOf(transport, frames)).toEqual([[false, "unticked"]]);
  });

  test("a row whose clone failed waits cloneFailed, and What holds work now lists it (P5-R39)", () => {
    const line = "clone failed on This machine: Repository not found";
    const failed = { ...state, hud: { ...state.hud, items: { "acme-demo-102": { ...item, next: line } } } };
    const transport = new FixtureTransport(failed);
    const frames = recorder(transport);
    transport.setHosts([LOCAL_HOST]);
    expect(waitsOf(transport, frames)).toEqual([[false, "cloneFailed"]]);
    expect(lastSnapshot(frames).holds).toEqual([{ item: "acme-demo-102", reason: line, wait: "cloneFailed" }]);
  });

  // Bounded resources: the engine holds a start on a machine whose free disk is under the floor.
  test("a start card holds an item for disk", () => {
    const line = "waits for free disk on This machine";
    const full = { ...state, hud: { ...state.hud, items: { "acme-demo-102": { ...item, next: line } } } };
    const transport = new FixtureTransport(full);
    const frames = recorder(transport);
    transport.setHosts([LOCAL_HOST]);
    expect(waitsOf(transport, frames)).toEqual([[false, "disk"]]);
    expect(lastSnapshot(frames).holds).toEqual([{ item: "acme-demo-102", reason: line, wait: "disk" }]);
    expect(lastSnapshot(frames).itemViews["acme-demo-102"]?.waits).toBe("disk");
  });

  // Bounded resources: every build or model place of the machine is in use, so the Item's build or call waits.
  test.each([
    ["waits for a build place on This machine", "buildPlace"],
    ["waits for a model place on This machine", "callPlace"],
  ] as const)("an Item whose line is %s waits %s, and What holds work now lists it", (line, wait) => {
    const full = { ...state, hud: { ...state.hud, items: { "acme-demo-102": { ...item, next: line } } } };
    const transport = new FixtureTransport(full);
    const frames = recorder(transport);
    transport.setHosts([LOCAL_HOST]);
    expect(waitsOf(transport, frames)).toEqual([[false, wait]]);
    expect(lastSnapshot(frames).holds).toEqual([{ item: "acme-demo-102", reason: line, wait }]);
    expect(lastSnapshot(frames).itemViews["acme-demo-102"]?.waits).toBe(wait);
  });

  test("while a ticked machine is on another GitHub account every row waits otherAccount", () => {
    const transport = new FixtureTransport(state);
    const frames = recorder(transport);
    transport.setHosts([LOCAL_HOST, { ...LOCAL_HOST, name: "box", kind: { type: "ssh", alias: "box" }, account: { kind: "other", login: "b", workspace: "reviewer-a" } }]);
    expect(waitsOf(transport, frames)).toEqual([[false, "otherAccount"]]);
  });
});

describe("installs and sign-ins on the fake engine (user-flow P5, D6, D7)", () => {
  const send = (transport: FixtureTransport, request: Record<string, unknown>) => transport.send({ req: String(request["type"]), host: "This machine", tool: "gh", ...request } as Request);
  const local = (transport: FixtureTransport) => lastSnapshot(recorder(transport)).hosts[0]!;

  test("a sign-in of GitHub shows its one-time code and the device address; a second press is refused", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    expect(await send(transport, { type: "tool.signIn" })).toMatchObject({ ok: true });
    expect(local(transport).actions).toEqual([expect.objectContaining({ tool: "gh", kind: "signIn", state: { kind: "running" }, code: "ABCD-1234", url: "https://github.com/login/device" })]);
    expect(await send(transport, { type: "tool.signIn" })).toMatchObject({ ok: false, error: { code: "invalid" } });
    expect(await send(transport, { type: "tool.cancel" })).toMatchObject({ ok: true });
    expect(local(transport).actions[0]!.state).toEqual({ kind: "failed", reason: "cancelled" });
  });

  test("a remote device's snapshot holds no code, address or output of an action (P5-R34)", () => {
    const signingIn = { ...LOCAL_HOST, actions: [{ tool: "gh" as const, kind: "signIn" as const, state: { kind: "running" as const }, tail: ["! First copy your one-time code: ABCD-1234"], code: "ABCD-1234", url: "https://github.com/login/device", startedAt: EMPTY.now }] };
    const remote = new FixtureTransport(loadFixture("working"), { device: "d1" });
    remote.setHosts([signingIn]);
    expect(local(remote).actions).toEqual([{ ...signingIn.actions[0], code: null, url: null, tail: [] }]);
    const desktop = new FixtureTransport(loadFixture("working"));
    desktop.setHosts([signingIn]);
    expect(local(desktop).actions).toEqual(signingIn.actions);
  });

  test("an install on a machine that is not ticked, or from a remote device, is refused", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    transport.setHosts([{ ...LOCAL_HOST, settings: { ...LOCAL_HOST.settings, agents: false } }]);
    expect(await send(transport, { type: "tool.install", tool: "claude" })).toMatchObject({ ok: false, error: { code: "invalid", message: "agents may not run on This machine" } });
    const remote = new FixtureTransport(loadFixture("working"), { device: "d1" });
    expect(await send(remote, { type: "tool.install", tool: "claude" })).toMatchObject({ ok: false, error: { code: "invalid" } });
  });

  test("a pasted code goes to the sign-in that waits for it, and the fake keeps no copy", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    expect(await send(transport, { type: "tool.code", code: "SECRET-1" })).toMatchObject({ ok: false, error: { code: "not_found" } });
    await send(transport, { type: "tool.signIn", tool: "claude" });
    // Final review C1: as the engine, a Claude Code sign-in waits for the code at once, with the page's address in
    // the same fact (`fixtures/samples/tool-action-claude-waits.json`).
    expect(local(transport).actions).toEqual([{ ...claudeWaits, startedAt: expect.any(String) }]);
    expect(await send(transport, { type: "tool.code", tool: "claude", code: "SECRET-1" })).toMatchObject({ ok: true });
    expect(local(transport).actions[0]!.state).toEqual({ kind: "running" });
    expect(JSON.stringify(local(transport))).not.toContain("SECRET-1");
  });

  test("the local machine with no agent tool is proposed unticked, with the engine's reason, and every host carries its commands", () => {
    const transport = new FixtureTransport(loadFixture("working"));
    transport.setHosts([{ ...LOCAL_HOST, probe: { ...LOCAL_HOST.probe!, claude: null } }]);
    const shown = local(transport) as HostView;
    expect(shown.proposed).toBe(false);
    expect(shown.proposedWhy).toBe("This machine has no agent tool: install Claude Code to run agents here.");
    expect(shown.settings.agents).toBe(true);
    expect(shown.commands?.find((each) => each.tool === "git")?.command).toBe("sudo apt install git");
  });
});

describe("a batch's report and its settings on the fake engine (P3 Tasks 6 and 16, Ruling R16)", () => {
  const item = (n: number, fields: Record<string, unknown>) => ({ n, repo: "acme/demo", title: `Item ${n}`, source: "board" as const, class: "todo" as const, worker: null, pr: null, next: "", history: {}, ...fields });
  const batch = (id: string, fields: Record<string, unknown>) => ({
    id,
    name: `batch ${id}`,
    mark: "E40",
    source: { type: "epic" as const, ref: "acme/demo#40" },
    iteration: null,
    state: "open" as const,
    newItems: "ask" as const,
    repos: ["acme/demo"],
    beganAt: Date.parse(EMPTY.now) - 3_600_000,
    ...fields,
  });
  const state = {
    ...EMPTY,
    hud: {
      ...EMPTY.hud,
      workspace: {
        ...EMPTY.hud.workspace,
        batches: {
          b2: batch("b2", { state: "done", doneAt: EMPTY.now }),
          b3: batch("b3", { source: { type: "label", repo: "acme/demo", label: "ui", milestone: null, search: null } }),
          b4: batch("b4", {}),
        },
      },
      items: {
        "acme-demo-1": item(1, { batch: "b2", class: "done", pr: { number: 11, review: null, gates: ["ok", "ok", "ok", "na"] } }),
        "acme-demo-2": item(2, { batch: "b2", class: "skipped" }),
        "acme-demo-3": item(3, { batch: "b2", class: "blocked" }),
        "acme-demo-4": item(4, { batch: "b3", class: "done" }),
        "acme-demo-5": item(5, { batch: "b4", class: "done" }),
        "acme-demo-6": item(6, { batch: "b4", class: "in-review", worker: { name: "gh-6", host: "This machine", state: "working" } }),
      },
    },
  } as unknown as typeof EMPTY;
  const settings = (fields: Record<string, unknown>): InboxDoc =>
    ({ kind: "batchSettings", batch: "b4", newItems: null, close: false, at: EMPTY.now, doneAt: null, note: null, ...fields }) as InboxDoc;

  test("a done batch and a growing batch all done for now each have a report; the facts the Items do not give come from the fixture", () => {
    const transport = new FixtureTransport({ ...state, reports: { b2: { sessions: 3, leftBehind: ["~/worktrees/gh-3"] } } });
    const frames = recorder(transport);
    const snapshot = lastSnapshot(frames);
    // The ended and left-blocked counts the chips read (Ruling R15): b2's blocked #3 is left blocked in a done batch.
    expect(snapshot.batchViews).toEqual({ b2: { allDone: false, items: 3, ended: 3, leftBlocked: 1 }, b3: { allDone: true, items: 1, ended: 1, leftBlocked: 0 }, b4: { allDone: false, items: 2, ended: 1, leftBlocked: 0 } });
    expect(Object.keys(snapshot.reports).toSorted()).toEqual(["b2", "b3"]);
    expect(snapshot.reports["b2"]).toMatchObject({
      tookSecs: 3600,
      merged: 1,
      skipped: 1,
      blocked: 1,
      sessions: 3,
      leftBehind: ["~/worktrees/gh-3"],
      items: [
        { item: "acme-demo-1", title: "Item 1", pr: { number: 11, url: "https://github.com/acme/demo/pull/11" }, outcome: "merged", reason: null },
        { item: "acme-demo-2", title: "Item 2", pr: null, outcome: "skipped", reason: null },
        { item: "acme-demo-3", title: "Item 3", pr: null, outcome: "blocked" },
      ],
    });
  });

  test("batchSettings changes an open batch at once; a close leaves its Items that have not ended loose, with their line", async () => {
    const transport = new FixtureTransport(state);
    const frames = recorder(transport);
    await transport.send(inboxAdd("c1", "1793354400000-batchSettings-c1", settings({ newItems: "start" })));
    expect(lastSnapshot(frames).state.workspace.batches["b4"]).toMatchObject({ newItems: "start", state: "open" });
    expect(lastSnapshot(frames).state.workspace.batches["b4"]).not.toHaveProperty("agentsAtOnce");
    await transport.send(inboxAdd("c2", "1793354400001-batchSettings-c2", settings({ close: true })));
    const after = lastSnapshot(frames).state;
    expect(after.workspace.batches["b4"]).toMatchObject({ state: "closed", doneAt: EMPTY.now });
    expect(after.items["acme-demo-5"]?.batch).toBe("b4");
    expect(after.items["acme-demo-6"]?.batch).toBeUndefined();
    expect(Object.values(after.items["acme-demo-6"]?.history ?? {})).toEqual(["left batch b4: closed"]);
    // The engine's slice keeps the newest taken batchSettings doc of each batch only.
    expect(transport.inbox().map((entry) => entry.id)).toEqual(["1793354400001-batchSettings-c2"]);
  });

  // Issue #35: a batch has no agents at once of its own; an older HUD's is read and dropped, never refused.
  test("a done batch takes a close only; a closed or unknown one is the engine's note; an old agents at once is dropped", async () => {
    const transport = new FixtureTransport(state);
    const frames = recorder(transport);
    await transport.send(inboxAdd("d0", "1793354399999-batchSettings-d0", settings({ batch: "b2", close: true, newItems: "start" })));
    expect(transport.inbox().find((entry) => entry.id === "1793354399999-batchSettings-d0")?.note).toBe("the batch is done: it takes only close");
    await transport.send(inboxAdd("d1", "1793354400000-batchSettings-d1", settings({ batch: "b2", close: true })));
    expect(lastSnapshot(frames).state.workspace.batches["b2"]).toMatchObject({ state: "closed", doneAt: EMPTY.now });
    expect(lastSnapshot(frames).reports["b2"]).toBeUndefined();
    await transport.send(inboxAdd("d2", "1793354400001-batchSettings-d2", settings({ batch: "b2", close: true })));
    expect(transport.inbox().map((entry) => [entry.id, entry.note])).toEqual([["1793354400001-batchSettings-d2", "no open batch has this id"]]);
    expect(await transport.send(inboxAdd("d3", "1793354400002-batchSettings-d3", settings({ agentsAtOnce: 5 })))).toMatchObject({ ok: true });
  });
});

describe("ratings and the usage rules on the fake engine (final fix wave I2, Ruling R48)", () => {
  const todo = (n: number, fields: Record<string, unknown> = {}) => ({ n, repo: "acme/demo", title: `Item ${n}`, source: "board" as const, class: "todo" as const, worker: null, pr: null, next: "was", history: {}, ...fields });
  /** The five hours at `percent`, resetting two hours after the fixture's now. */
  const usage = (percent: number) => ({
    model: "Opus",
    modelId: "opus",
    effort: null,
    fiveHour: { usedPercentage: percent, resetsAt: "2026-10-30T12:00:00.000Z" },
    sevenDay: { usedPercentage: 40, resetsAt: "2026-11-03T00:00:00.000Z" },
    at: EMPTY.now,
  });
  const state = (percent: number) =>
    ({
      ...EMPTY,
      hud: { ...EMPTY.hud, workspace: { ...EMPTY.hud.workspace, usage: usage(percent) }, items: { "acme-demo-7": todo(7), "acme-demo-8": todo(8, { tier: "c2/high" }) } },
      ratingsInFlight: ["acme-demo-7", "acme-demo-8"],
    }) as unknown as typeof EMPTY;
  const settingsDoc = (fields: Record<string, unknown>): InboxDoc => ({ kind: "settings", at: EMPTY.now, doneAt: null, note: null, ...fields }) as InboxDoc;

  // The ranges of a `settings` doc are the engine's gate (`InboxDoc::validate`, its tests): the fake takes the doc.
  test("a settings doc is taken at once, with no note", async () => {
    const transport = new FixtureTransport(structuredClone(EMPTY));
    expect(await transport.send(inboxAdd("a3", "1793354400000-settings-a3", settingsDoc({ usageRules: { askAbove: null, holdAbove: 90 }, rateAskAbove: 25 })))).toMatchObject({ ok: true });
    expect(transport.inbox().find((entry) => entry.kind === "settings")).toMatchObject({ rateAskAbove: 25, doneAt: EMPTY.now, note: null });
  });

  // Issue #102: the engine's agents poll says whether each followed Worker's session runs a turn; a fixture says which.
  test("an Item's session is the fixture's, shown only while it has a Worker, and the driver changes it", () => {
    const fixture = state(40);
    const items = (fixture.hud.items ?? {}) as Record<string, Record<string, unknown>>;
    const seven = items["acme-demo-7"];
    if (seven) {
      seven["worker"] = { state: "working", port: null, host: "This machine" };
    }
    const transport = new FixtureTransport({ ...fixture, sessions: { "acme-demo-7": "idle", "acme-demo-8": "busy" } });
    const frames = recorder(transport);
    expect(lastSnapshot(frames).itemViews["acme-demo-7"]?.session).toBe("idle");
    expect(lastSnapshot(frames).itemViews["acme-demo-8"]).not.toHaveProperty("session");
    transport.setSessions({ "acme-demo-7": "busy" });
    expect(lastSnapshot(frames).itemViews["acme-demo-7"]?.session).toBe("busy");
  });

  test("a review item's view is the fake engine's own, under what a fixture or a driver sets", () => {
    const transport = new FixtureTransport({ ...loadFixture("reviews"), reviewViews: { "acme-api-482": { reading: true } } });
    const frames = recorder(transport);
    expect(lastSnapshot(frames).itemViews["acme-api-482"]?.review).toMatchObject({ opened: true, reading: true });
    expect(lastSnapshot(frames).itemViews["acme-api-497"]?.review).toMatchObject({ opened: true, reading: false });
    transport.setReviewViews({ "acme-api-497": { lane: { inLane: true, approvesByItself: false, sending: false } } });
    expect(lastSnapshot(frames).itemViews["acme-api-482"]?.review?.reading).toBe(false);
    expect(lastSnapshot(frames).itemViews["acme-api-497"]?.review?.lane?.inLane).toBe(true);
  });

  test("an unrated Item whose rating the fixture sends is ratingInFlight; a rated one is not, nor one the driver takes out", () => {
    const transport = new FixtureTransport(state(40));
    const frames = recorder(transport);
    expect(lastSnapshot(frames).itemViews["acme-demo-7"]?.ratingInFlight).toBe(true);
    expect(lastSnapshot(frames).itemViews["acme-demo-8"]).not.toHaveProperty("ratingInFlight");
    transport.setRatingsInFlight([]);
    expect(lastSnapshot(frames).itemViews["acme-demo-7"]).not.toHaveProperty("ratingInFlight");
  });

  test("above holdAbove the rating waits with the engine's line, listed in no hold, and goes on once the rule holds no more", async () => {
    const transport = new FixtureTransport(state(97));
    const frames = recorder(transport);
    const held = lastSnapshot(frames);
    expect(held.state.items["acme-demo-7"]?.next).toBe("usage above 95 %: rates when usage drops");
    expect(held.itemViews["acme-demo-7"]).not.toHaveProperty("ratingInFlight");
    // The engine's `holds_now` lists starts only: a held call is no start.
    expect(held.holds).toEqual([]);
    // The rule off: the kept line comes back and the rating runs.
    await transport.send(inboxAdd("s1", "1793354400000-settings-s1", settingsDoc({ usageRules: { askAbove: 80, holdAbove: null } })));
    const free = lastSnapshot(frames);
    expect(free.state.items["acme-demo-7"]?.next).toBe("was");
    expect(free.itemViews["acme-demo-7"]?.ratingInFlight).toBe(true);
  });
});

describe("the flow an Item runs (user-flow P4 Task 16)", () => {
  const TODO = { n: 15, repo: "acme/demo", title: "Fix total rounding", source: "board", class: "todo", worker: null, pr: null, history: {} };
  const command = (item: string, flow: string): InboxDoc => ({ kind: "command", type: "changeFlow", item, flow, at: EMPTY.now, doneAt: null, note: null }) as InboxDoc;

  test("changeFlow before the start changes the Item's flow; after it the note says the flow is fixed", async () => {
    const hud = { ...EMPTY.hud, items: { "acme-demo-15": TODO, "acme-demo-16": { ...TODO, n: 16, step: "implement", worker: { state: "working", port: 3101, host: "This machine" } } } };
    const transport = new FixtureTransport({ ...EMPTY, hud } as never);
    const frames = recorder(transport);
    await transport.send(inboxAdd("c1", "1-command-a", command("acme-demo-15", "quick-fix")));
    await transport.send(inboxAdd("c2", "2-command-a", command("acme-demo-16", "research")));
    const last = lastSnapshot(frames);
    expect(last.state.items["acme-demo-15"]?.flow).toBe("quick-fix");
    expect(last.state.items["acme-demo-16"]?.flow).toBeUndefined();
    expect(last.inbox.find((entry) => entry.id === "2-command-a")?.note).toBe("the flow is fixed once the Item started");
  });

  test("Add work's picked flows go to the Items it makes", async () => {
    const transport = new FixtureTransport(EMPTY as never);
    const frames = recorder(transport);
    const doc = { kind: "addWork", refs: ["acme/demo#17", "acme/demo#18"], hold: false, flows: { "acme/demo#18": "research" }, at: EMPTY.now, doneAt: null, note: null } as InboxDoc;
    await transport.send(inboxAdd("a1", "1-addWork-a", doc));
    const items = lastSnapshot(frames).state.items;
    expect(items["acme-demo-17"]?.flow).toBeUndefined();
    expect(items["acme-demo-18"]?.flow).toBe("research");
  });
});
