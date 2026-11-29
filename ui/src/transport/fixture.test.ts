import cloneFolderCases from "../../../fixtures/clone-folder-cases.json" with { type: "json" };
import claudeWaits from "../../../fixtures/samples/tool-action-claude-waits.json" with { type: "json" };
import { describe, expect, test } from "vitest";
import mergeCases from "../../../fixtures/merge-cases.json";
import type { HostSettings } from "../protocol/generated/HostSettings";
import type { HostTestResult } from "../protocol/generated/HostTestResult";
import type { FlowLayer } from "../protocol/generated/FlowLayer";
import type { FlowPreview } from "../protocol/generated/FlowPreview";
import type { FlowsExport } from "../protocol/generated/FlowsExport";
import type { FlowsImport } from "../protocol/generated/FlowsImport";
import type { FlowsSaved } from "../protocol/generated/FlowsSaved";
import type { FlowVersion } from "../protocol/generated/FlowVersion";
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
import { FIXTURE_NAMES, FIXTURE_NEW_PAIRING_CODE, FIXTURE_PAIRING_CODE, FixturePairing, FixtureTransport, fakeCloneFolder, GATEWAY_OFF, loadFixture } from "./fixture";
import { NOT_A_CODE, pairRefusalText } from "../model/pairing";
import { emptyFlowPatch, emptyLayer, emptyPatch } from "../model/flowLayers";
import reviewFrame from "../../../engine/prompts/review.frame.md?raw";
import reviewText from "../../../engine/prompts/review.md?raw";
import workerText from "../../../engine/prompts/worker.md?raw";
import planReviewerText from "../../../engine/prompts/review-plan.md?raw";
import planReviewerFrame from "../../../engine/prompts/review-plan.frame.md?raw";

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

  test("fixture transport snapshots carry the local host and github ok", () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const snapshot = lastSnapshot(recorder(transport));
    expect(snapshot.hosts.map(({ name, kind, state }) => ({ name, kind, state }))).toEqual([
      { name: "This machine", kind: { type: "local" }, state: { type: "ok" } },
    ]);
    expect(snapshot.hostCandidates).toEqual([]);
    expect(snapshot.github).toEqual({ state: "ok" });
    expect(snapshot.gateway).toEqual({ enabled: false, port: 18765, listening: false, error: null, devices: [] });
  });

  describe("the gateway, as the engine's rules", () => {
    test("gateway.set commits the settings and refuses a port below 1024", async () => {
      const transport = new FixtureTransport(loadFixture("working"));
      const frames = recorder(transport);
      const low = await transport.send({ type: "gateway.set", req: "g1", enabled: true, port: 80 });
      expect([low.ok, low.error?.code]).toEqual([false, "invalid"]);

      const set = await transport.send({ type: "gateway.set", req: "g2", enabled: true, port: 18800 });

      expect(set.ok).toBe(true);
      expect(lastSnapshot(frames).gateway).toMatchObject({ enabled: true, port: 18800, listening: false });
    });

    test("gateway.pair answers an 8-letter code good for 5 minutes, and a bad name is invalid", async () => {
      const transport = new FixtureTransport(loadFixture("working"));
      const reply = await transport.send({ type: "gateway.pair", req: "p1", name: "Pixel 9" });
      expect(reply.result).toEqual({ code: expect.stringMatching(/^[0-9A-HJKMNP-TV-Z]{8}$/), expiresAt: "2026-10-30T10:05:00.000Z" });
      const bad = await transport.send({ type: "gateway.pair", req: "p2", name: "a\nb" });
      expect(bad.error?.code).toBe("invalid");
    });

    test("each gateway.pair's code differs from the one before, as the engine's new code replaces the last", async () => {
      const transport = new FixtureTransport(loadFixture("working"));
      const codes = [];
      for (const req of ["p1", "p2", "p3"]) {
        codes.push(((await transport.send({ type: "gateway.pair", req, name: "Pixel 9" })).result as { code: string }).code);
      }
      expect(codes).toEqual([FIXTURE_PAIRING_CODE, FIXTURE_NEW_PAIRING_CODE, FIXTURE_PAIRING_CODE]);
    });

    test("failNext refuses the next request with that code", async () => {
      const transport = new FixtureTransport(loadFixture("working"));
      transport.failNext("invalid");
      expect((await transport.send({ type: "gateway.pair", req: "p1", name: "Pixel 9" })).error?.code).toBe("invalid");
      expect((await transport.send({ type: "gateway.pair", req: "p2", name: "Pixel 9" })).ok).toBe(true);
    });

    test("gateway.revoke of an unknown device is not_found", async () => {
      const transport = new FixtureTransport(loadFixture("working"));
      const reply = await transport.send({ type: "gateway.revoke", req: "v1", device: "00000000000000a1" });
      expect(reply.error?.code).toBe("not_found");
    });

    test("gateway.revoke of a seeded device commits the list without it", async () => {
      const phone = { id: "00000000000000a1", name: "Phone", pairedAt: "2026-10-30T09:00:00Z", lastSeenAt: "2026-10-30T09:59:00Z", connected: false };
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
      await transport.send({ type: "gateway.set", req: "g1", enabled: true, port: 18800 });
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
    const settings = { claudePath: "/opt/acme/claude", ghPath: null, cloneRoots: ["/home/reviewer-a/code"], qaAddress: "acme-box.ts.net", agentsAtOnce: 2, agents: true };
    const reply = await transport.send({
      type: "hosts.set",
      req: "h1",
      hosts: [
        { name: "globex", kind: { type: "wsl", distro: "globex" }, settings: { claudePath: null, ghPath: null, cloneRoots: [], qaAddress: null, agentsAtOnce: 2, agents: true } },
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
    const NO_SETTINGS = { claudePath: null, ghPath: null, cloneRoots: [], qaAddress: null, agentsAtOnce: 2, agents: true };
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

  test("a second doc of one setting is stamped after the first, as the engine's take_time (W3)", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const frames = recorder(transport);
    const ahead: InboxDoc = { kind: "repoSettings", repo: "acme/demo", workerCeiling: "c2/high", at: "2026-11-07T10:01:00.000Z", doneAt: null, note: null };
    const behind: InboxDoc = { ...ahead, repo: "Acme/Demo", workerCeiling: "c2/medium", at: "2026-11-07T10:00:00.000Z" };
    const other: InboxDoc = { ...ahead, repo: "acme/api", at: "2026-11-07T10:00:30.000Z" };

    expect(await transport.send(inboxAdd("r1", "1793354460000-repoSettings-a", ahead))).toMatchObject({ ok: true });
    expect(await transport.send(inboxAdd("r2", "1793354400000-repoSettings-b", behind))).toMatchObject({ ok: true });
    expect(await transport.send(inboxAdd("r3", "1793354430000-repoSettings-c", other))).toMatchObject({ ok: true });

    const doneAt = (id: string) => lastSnapshot(frames).inbox.find((entry) => entry.id === id)?.doneAt;
    const first = doneAt("1793354460000-repoSettings-a");
    expect(first).not.toBeNull();
    expect(Date.parse(doneAt("1793354400000-repoSettings-b") ?? "")).toBe(Date.parse(first ?? "") + 1);
    expect(doneAt("1793354430000-repoSettings-c")).toBe(first);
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

  test("its code is the one the fake engine's gateway.pair answers", async () => {
    const reply = await new FixtureTransport(loadFixture("working")).send({ type: "gateway.pair", req: "p1", name: "Phone" });
    expect((reply.result as { code: string }).code).toBe(FIXTURE_PAIRING_CODE);
  });
});

// User-flow P4 Task 1: the skills went (D15); the snapshot carries each repository's flows and My defaults, with no
// prompt's text; the flow requests answer in the engine's shape and words (Task 15: flow.preview, flows.history,
// flows.compare, flows.export, from the taken flows docs).
describe("FixtureTransport flows, as the engine's", () => {
  const flowsDoc = (layer: FlowLayer, at = "2026-10-30T10:00:00.000Z"): InboxDoc => ({ kind: "flows", repo: "acme/demo", layer, at, doneAt: null, note: null });
  test("an accepted flow file is the layer under a repository's own: each value says the value below SET HERE (Ruling R41)", () => {
    const fixture = loadFixture("working");
    const repo = "acme/demo";
    // A taken `flows` doc names the repository: its own layer, empty.
    const own = { id: "1793354400000-flows-a", ...flowsDoc({ shared: null, flows: {}, labelRules: null, deleted: [] }), doneAt: "2026-10-30T10:00:00.000Z" } as InboxEntry;
    const file: FlowLayer = { shared: null, flows: { feature: { name: null, kind: null, steps: { qa: { on: false, decides: null, model: null, instructions: null, prompt: null, runWhen: null, ifFails: null, options: null } }, own: null } }, labelRules: [{ label: "docs", flow: "quick-fix" }], deleted: [] };
    const snapshot = lastSnapshot(recorder(new FixtureTransport({ ...fixture, inbox: [...fixture.inbox, own], flowFiles: { [repo]: file } })));
    const shown = snapshot.flows[repo]!;
    const qa = shown.flows.find(({ id }) => id === "feature")!.steps.find(({ key }) => key === "qa")!;
    expect([qa.settings.on, qa.sources.on]).toEqual([false, "repoFile"]);
    expect([qa.below?.settings.on, qa.below?.sources.on]).toEqual([false, "repoFile"]);
    expect(shown.labelRulesBelow).toEqual({ value: [{ label: "docs", flow: "quick-fix" }], source: "repoFile" });
  });

  test("each connected repository has the five built-in flows, My defaults its defaults, and no prompt text travels", () => {
    const snapshot = lastSnapshot(recorder(new FixtureTransport(loadFixture("working"))));

    expect(snapshot).not.toHaveProperty("skills");
    expect(Object.keys(snapshot.flows)).toEqual(snapshot.repos.map(({ repo }) => repo));
    for (const { flows, labelRules, file } of Object.values(snapshot.flows)) {
      expect(flows!.map(({ id, kind }) => [id, kind])).toEqual([
        ["feature", "code"],
        ["quick-fix", "code"],
        ["quick-task", "code"],
        ["research", "research"],
        ["brainstorm", "brainstorm"],
      ]);
      expect([labelRules, file]).toEqual([{ value: [], source: "default" }, null]);
    }
    const feature = snapshot.myDefaults.flows.find(({ id }) => id === "feature")!;
    expect(feature.steps.map(({ number }) => number)).toEqual(["1", "2", "3", "4", "4b", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15"]);
    expect(feature.steps.filter(({ required }) => required).map(({ key }) => key)).toEqual(["issue", "rate", "workspace", "implement", "publish", "cleanUp"]);
    expect([snapshot.myDefaults.permissionMode, snapshot.myDefaults.workerFloor, snapshot.myDefaults.workerCeiling]).toEqual([
      { value: "safeAuto", source: { kind: "default" } },
      { value: "c1/medium", source: { kind: "default" } },
      { value: "c3/high", source: { kind: "default" } },
    ]);
    // The snapshot says whether a full prompt is set, never its text.
    const steps = [...snapshot.myDefaults.flows, ...Object.values(snapshot.flows).flatMap((repo) => repo!.flows)].flatMap((flow) => flow.steps);
    expect(steps.every(({ settings, promptSet, reviewerPromptSet }) => settings.prompt === null && promptSet === null && reviewerPromptSet === null)).toBe(true);
    expect(steps.every(({ settings }) => settings.reviewerPrompt === undefined)).toBe(true);
  });

  test("flow.preview walks a flow on an issue in the engine's words, and commits nothing (board 3.7, D22)", async () => {
    // The parity state connects acme/demo; its #102 is board 3.7's issue, with no rating yet and no dev server.
    const transport = new FixtureTransport(loadFixture("parity"));
    const before = (await transport.send({ type: "hello", req: "h", protocol: PROTOCOL_VERSION })).rev;
    const reply = await transport.send({ type: "flow.preview", req: "f1", repo: "acme/demo", flow: "feature", ref: "#102" });

    expect(reply).toMatchObject({ ok: true, rev: before });
    const preview = (reply as { result: FlowPreview }).result;
    expect(preview.title).toBe("#102 Add CSV export");
    const row = (key: string) => preview.rows.find((each) => each.key === key);
    expect([row("issue"), row("start"), row("plan"), row("qa"), row("merge")].map((each) => [each?.number, each?.name, each?.verdict])).toEqual([
      ["1", "Read or create the issue", { kind: "runs" }],
      ["3", "Start", { kind: "asksYou", why: "you start it" }],
      // No rating on the Item: a rule that reads one depends on it (D22).
      ["5", "Plan", { kind: "dependsOn", why: "the rating: runs when the rating asks for a plan" }],
      ["10", "Manual QA", { kind: "skipped", why: "no dev server" }],
      ["13", "Merge", { kind: "asksYou", why: "your Yes" }],
    ]);
    expect(preview.needsYou).toEqual(["Start", "Merge"]);
    // The engine's refusals: a repository not connected, an issue it does not know, a flow it does not have.
    expect(await transport.send({ type: "flow.preview", req: "f2", repo: "acme/none", flow: "feature", ref: "#1" })).toMatchObject({ ok: false, error: { code: "invalid", message: "not a connected repository: acme/none" } });
    expect(await transport.send({ type: "flow.preview", req: "f3", repo: "acme/demo", flow: "feature", ref: "acme/other#1" })).toMatchObject({ ok: false, error: { code: "invalid", message: "not an issue of acme/demo: acme/other#1" } });
    expect(await transport.send({ type: "flow.preview", req: "f4", repo: "acme/demo", flow: "f9", ref: "#102" })).toMatchObject({ ok: false, error: { code: "not_found", message: "acme/demo has no flow f9" } });
    expect(await transport.send({ type: "flow.preview", req: "f5", repo: "acme/demo", flow: "feature", ref: "#999" })).toMatchObject({ ok: false, error: { code: "not_found", message: "no issue acme/demo#999" } });
  });

  test("flows.history, flows.compare and flows.export answer from the taken flows docs, in the engine's keys", async () => {
    const transport = new FixtureTransport(loadFixture("parity"));
    const first: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { qa: { ...emptyPatch(), on: false } } } } };
    const second: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { qa: { ...emptyPatch(), on: false }, checks: { ...emptyPatch(), ifFails: "retry" } } } } };
    await transport.send(inboxAdd("a", "1-flows-demo", flowsDoc(first, "2026-10-30T10:00:00.000Z")));
    await transport.send(inboxAdd("b", "2-flows-demo", flowsDoc(second, "2026-10-30T11:00:00.000Z")));

    const history = await transport.send({ type: "flows.history", req: "h", repo: "acme/demo" });
    expect((history as { result: FlowVersion[] }).result.map(({ doc, by, changes }) => [doc, by, changes])).toEqual([
      ["2-flows-demo", "desktop", [{ key: "feature.checks.ifFails", step: "checks", from: "stop", to: "retry" }]],
      ["1-flows-demo", "desktop", [{ key: "feature.qa.on", step: "qa", from: "on", to: "off" }]],
    ]);
    expect(await transport.send({ type: "flows.compare", req: "c", repo: "acme/demo", flow: "feature" })).toMatchObject({
      ok: true,
      result: [
        { key: "feature.checks.ifFails", step: "checks", from: "stop", to: "retry" },
        { key: "feature.qa.on", step: "qa", from: "on", to: "off" },
      ],
    });
    const exported = await transport.send({ type: "flows.export", req: "e", repo: "acme/demo", flow: null });
    expect((exported as { result: FlowsExport }).result.text).toBe('{\n  "jarvis": 1,\n  "flows": {\n    "feature": {\n      "steps": {\n        "checks": {\n          "ifFails": "retry"\n        },\n        "qa": {\n          "on": false\n        }\n      }\n    }\n  }\n}\n');
    expect(await transport.send({ type: "flows.compare", req: "x", repo: "acme/demo", flow: "f9" })).toMatchObject({ ok: false, error: { code: "not_found" } });
  });

  test("flows.import answers the engine's FlowsImport: the changes from now, each new command, what it left out and the layer; or the line", async () => {
    const transport = new FixtureTransport(loadFixture("parity"));
    const docs: FlowLayer = { ...emptyLayer(), flows: { f1: { ...emptyFlowPatch(), name: "Docs only", kind: "code" } } };
    await transport.send(inboxAdd("a", "1-flows-demo", flowsDoc(docs)));
    const file = {
      jarvis: 1,
      flows: {
        feature: { own: [{ id: "o1", point: "afterImplement", kind: { kind: "command", command: "pnpm audit --prod" }, name: "Audit", settings: { on: true, decides: "automatic", runWhen: { kind: "always" }, ifFails: "stop", options: { kind: "none" } } }] },
        f1: { name: "Spikes", kind: "research" },
      },
    };
    const reply = await transport.send({ type: "flows.import", req: "i", repo: "acme/demo", text: JSON.stringify(file, null, 2) });
    expect(reply.ok).toBe(true);
    const read = reply.result as Extract<FlowsImport, { changes: unknown }>;
    expect(read.changes).toEqual([{ key: "feature.own", step: "o1", from: null, to: "Command · pnpm audit --prod after Implement" }]);
    expect(read.newCommands).toEqual(["pnpm audit --prod"]);
    // Ruling R36: the file's f1 names another kind than the local f1: left out, named, the local flow kept.
    expect(read.leftOut).toEqual(["Spikes in the file has the id of your flow Docs only, with another kind"]);
    expect(read.layer?.flows["f1"]).toMatchObject({ name: "Docs only", kind: "code" });
    expect(read.layer?.flows["feature"]?.own?.[0]?.id).toBe("o1");
    // Nothing commits: a read.
    expect(reply.rev).toBe((await transport.send({ type: "flows.history", req: "h", repo: "acme/demo" })).rev);

    expect((await transport.send({ type: "flows.import", req: "j", repo: "acme/demo", text: '{\n  "jarvis": 1,\n  "flows": {},\n  "allowList": []\n}\n' })).result).toEqual({ line: 4, why: '"allowList": a flow file holds no permission or allow list' });
    expect((await transport.send({ type: "flows.import", req: "k", repo: "acme/demo", text: '{\n  "jarvis": 1,\n  "flows": {\n' })).result).toMatchObject({ line: 4 });
    expect(await transport.send({ type: "flows.import", req: "l", repo: "acme/none", text: "{}" })).toMatchObject({ ok: false, error: { code: "invalid", message: "not a connected repository: acme/none" } });
  });

  test("flows.import compares over every layer, as the engine's change_from_now: My defaults included", async () => {
    const transport = new FixtureTransport(loadFixture("parity"));
    const qaOff: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { qa: { ...emptyPatch(), on: false } } } } };
    const mine = { kind: "myDefaults", flows: qaOff, at: "2026-10-30T09:00:00.000Z", doneAt: null, note: null } as InboxDoc;
    expect(await transport.send(inboxAdd("m", "1-myDefaults-a", mine))).toMatchObject({ ok: true });
    const docs: FlowLayer = { ...emptyLayer(), flows: { f1: { ...emptyFlowPatch(), name: "Docs only", kind: "code" } } };
    await transport.send(inboxAdd("a", "2-flows-demo", flowsDoc(docs)));

    // A value equal to the one My defaults give is no change; a label rule naming the local flow is kept and named.
    const file = { jarvis: 1, flows: { feature: { steps: { qa: { on: false } } } }, labelRules: [{ label: "docs", flow: "f1" }] };
    const read = (await transport.send({ type: "flows.import", req: "i", repo: "acme/demo", text: JSON.stringify(file, null, 2) })).result as Extract<FlowsImport, { changes: unknown }>;
    expect(read.changes).toEqual([{ key: "labelRules.docs", step: null, from: null, to: "f1" }]);
    expect(read.layer?.labelRules).toEqual([{ label: "docs", flow: "f1" }]);

    // The engine's rules of the flows, over My defaults: refused at line 1 with the reason.
    const broken = { jarvis: 1, flows: { feature: { steps: { publish: { on: false } } } } };
    expect((await transport.send({ type: "flows.import", req: "j", repo: "acme/demo", text: JSON.stringify(broken, null, 2) })).result).toMatchObject({ line: 1, why: expect.stringMatching(/^feature: step 11 Open the PR is Required and cannot be off; /) });
  });

  test("flows.restore answers the change from now to a saved version; a restores doc takes that version's whole layer, prompts included", async () => {
    const transport = new FixtureTransport(loadFixture("parity"));
    const first: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { implement: { ...emptyPatch(), prompt: "Old way." } } } } };
    const second: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { qa: { ...emptyPatch(), on: false } } }, f1: { ...emptyFlowPatch(), name: "Docs only", kind: "code" } } };
    await transport.send(inboxAdd("a", "1-flows-demo", flowsDoc(first, "2026-10-30T10:00:00.000Z")));
    await transport.send(inboxAdd("b", "2-flows-demo", flowsDoc(second, "2026-10-30T11:00:00.000Z")));

    const reply = await transport.send({ type: "flows.restore", req: "r", repo: "acme/demo", version: "1-flows-demo" });
    expect(reply.result).toEqual({
      changes: [
        { key: "feature.implement.prompt", step: "implement", from: null, to: "set" },
        { key: "feature.qa.on", step: "qa", from: "off", to: "on" },
        { key: "f1", step: null, from: "Docs only", to: null },
      ],
      newCommands: ["prompt of Implement, tests first"],
      leftOut: [],
    });
    expect(await transport.send({ type: "flows.restore", req: "s", repo: "acme/demo", version: "9-flows-demo" })).toMatchObject({ ok: false, error: { code: "not_found", message: "acme/demo has no saved version 9-flows-demo" } });

    // The mark: whatever layer the doc carries, the engine takes the version's.
    expect(await transport.send(inboxAdd("c", "3-flows-demo", { ...flowsDoc(second, "2026-10-30T12:00:00.000Z"), restores: "1-flows-demo" } as InboxDoc))).toMatchObject({ ok: true });
    const taken = transport.inbox().find((entry) => entry.id === "3-flows-demo");
    expect(taken?.kind === "flows" ? [taken.layer.flows["f1"], taken.layer.flows["feature"]?.steps.qa] : null).toEqual([undefined, undefined]);
    const read = await transport.send({ type: "prompt.get", req: "p", repo: "acme/demo", flow: "feature", step: "implement", which: "main" });
    expect(read.result).toMatchObject({ editable: "Old way.", source: "setHere" });
    expect(await transport.send(inboxAdd("d", "4-flows-demo", { ...flowsDoc(second, "2026-10-30T13:00:00.000Z"), restores: "9-flows-demo" } as InboxDoc))).toMatchObject({ ok: false, error: { code: "not_found" } });
  });

  test("flows.save answers FlowsSaved, or the engine's refusal; a remote device may not send it", async () => {
    const transport = new FixtureTransport(loadFixture("parity"));
    const saved = await transport.send({ type: "flows.save", req: "s", repo: "acme/demo" });
    expect(saved).toMatchObject({ ok: true, result: { number: expect.any(Number), held: [] } });
    const result = saved.result as FlowsSaved;
    expect(result.branch).toMatch(/^jarvis\/flows-[0-9a-f]{12}$/);
    expect(result.url).toBe(`https://github.com/acme/demo/pull/${result.number}`);

    // A driver sets what the engine answers next: the write guard's lines, or a refusal.
    transport.setFlowsSave({ ok: true, result: { branch: "jarvis/flows-<commit>", number: null, url: null, held: ["would push jarvis/flows-<commit>", "would open a PR for jarvis/flows-<commit>"] } });
    expect((await transport.send({ type: "flows.save", req: "t", repo: "acme/demo" })).result).toMatchObject({ number: null, held: ["would push jarvis/flows-<commit>", "would open a PR for jarvis/flows-<commit>"] });
    transport.setFlowsSave({ ok: false, error: { code: "invalid", message: "the repository already has this flow file" } });
    expect(await transport.send({ type: "flows.save", req: "u", repo: "acme/demo" })).toMatchObject({ ok: false, error: { code: "invalid", message: "the repository already has this flow file" } });
    expect(await transport.send({ type: "flows.save", req: "v", repo: "acme/none" })).toMatchObject({ ok: false, error: { code: "invalid", message: "not a connected repository: acme/none" } });

    const remote = new FixtureTransport(loadFixture("parity"), { device: "Phone" });
    expect(await remote.send({ type: "flows.save", req: "w", repo: "acme/demo" })).toMatchObject({
      ok: false,
      error: { code: "invalid", message: "flows.save pushes with the desktop user's credentials; save to the repository at the desktop" },
    });
  });

  const PROMPT: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { implement: { ...emptyPatch(), prompt: "My way.", instructions: "Mine." } } } } };

  test("a taken flows doc is the repository's whole layer: SET HERE in the snapshot, its prompt out of it, prompt.get reads it", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const frames = recorder(transport);
    expect(await transport.send(inboxAdd("a", "1-flows-demo", flowsDoc(PROMPT)))).toMatchObject({ ok: true });

    const snapshot = lastSnapshot(frames);
    const implement = snapshot.flows["acme/demo"]!.flows[0]!.steps.find(({ key }) => key === "implement")!;
    expect([implement.settings.instructions, implement.sources.instructions, implement.settings.prompt, implement.promptSet]).toEqual(["Mine.", "setHere", null, "setHere"]);
    const entry = snapshot.inbox.find(({ id }) => id === "1-flows-demo") as Extract<InboxEntry, { kind: "flows" }>;
    expect(entry.layer.flows["feature"]?.steps.implement?.prompt).toBeNull();
    expect(await transport.send({ type: "prompt.get", req: "p", repo: "acme/demo", flow: "feature", step: "implement", which: "main" })).toMatchObject({ ok: true, result: { editable: "My way.", source: "setHere" } });

    // A newer doc that leaves the prompt out resets it, as the engine's whole layer does.
    expect(await transport.send(inboxAdd("b", "2-flows-demo", flowsDoc(emptyLayer(), "2026-10-30T10:01:00.000Z")))).toMatchObject({ ok: true });
    expect(await transport.send({ type: "prompt.get", req: "q", repo: "acme/demo", flow: "feature", step: "implement", which: "main" })).toMatchObject({ ok: true, result: { editable: workerText, source: "default" } });
  });

  test("a flows doc with a plan reviewer's prompt over 64 KiB is invalid with its reason line, not too_large (Rulings R29, R30)", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const layer: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { plan: { ...emptyPatch(), reviewerPrompt: "x".repeat(64 * 1024 + 1) } } } } };
    const reply = await transport.send(inboxAdd("a", "1-flows-demo", flowsDoc(layer)));
    expect(reply).toMatchObject({ ok: false, error: { code: "invalid" } });
    expect((reply.error?.message ?? "").split("\n")).toContain("feature step 5: a full prompt is over 64 KiB");
  });

  test("a flows doc that switches off a needed or a Required step is invalid, every reason one per line", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const layer: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { merge: { ...emptyPatch(), on: false }, publish: { ...emptyPatch(), on: false } } } } };
    const reply = await transport.send(inboxAdd("a", "1-flows-demo", flowsDoc(layer)));
    expect(reply).toMatchObject({ ok: false, error: { code: "invalid" } });
    expect(reply.error?.message.split("\n")).toEqual([
      "feature: step 11 Open the PR is Required and cannot be off",
      "feature: step 12 Follow CI and reviews needs step 11 Open the PR, which is off",
      "feature: step 14 After the merge needs step 13 Merge, which is off",
    ]);
  });

  test("deleting_a_flow_a_rule_names_is_refused", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const made: FlowLayer = { ...emptyLayer(), flows: { f1: { ...emptyFlowPatch(), name: "Docs only", kind: "code" } }, labelRules: [{ label: "docs", flow: "f1" }] };
    expect(await transport.send(inboxAdd("a", "1-flows-demo", flowsDoc(made)))).toMatchObject({ ok: true });

    // D3: a user flow a label rule names cannot be deleted; the refusal names the rule.
    const deleted: FlowLayer = { ...made, flows: {}, deleted: ["f1"] };
    const reply = await transport.send(inboxAdd("b", "2-flows-demo", flowsDoc(deleted, "2026-10-30T10:01:00.000Z")));
    expect(reply).toMatchObject({ ok: false, error: { code: "invalid" } });
    expect(reply.error?.message.split("\n")).toContain('f1 cannot be deleted: the label rule "docs" names it');
    // A built-in flow is never deleted, only reset; a rule to a flow the repository lacks is refused.
    const builtIn = await transport.send(inboxAdd("c", "3-flows-demo", flowsDoc({ ...emptyLayer(), deleted: ["feature"], labelRules: [{ label: "x", flow: "f9" }] }, "2026-10-30T10:02:00.000Z")));
    expect(builtIn.error?.message.split("\n")).toEqual(["feature: a built-in flow cannot be deleted, only reset", 'the label rule "x" names f9, which is deleted']);
  });

  const OWN_SETTINGS = { on: true, decides: "automatic" as const, model: null, instructions: null, prompt: null, runWhen: { kind: "always" as const }, ifFails: "stop" as const, options: { kind: "checks" as const, fixRounds: 3 } };

  test("an own step the engine refuses: its type at a point it may not take, a text over 4 KiB", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const layer: FlowLayer = {
      ...emptyLayer(),
      flows: {
        feature: {
          ...emptyFlowPatch(),
          own: [
            { id: "o1", point: "afterPlan", kind: { kind: "command", command: "npm run lint" }, name: "Lint", settings: OWN_SETTINGS },
            { id: "o2", point: "afterImplement", kind: { kind: "gate", question: "x".repeat(5000) }, name: "Ask", settings: OWN_SETTINGS },
          ],
        },
      },
    };
    const reply = await transport.send(inboxAdd("a", "1-flows-demo", flowsDoc(layer)));
    expect(reply.error?.message.split("\n")).toEqual(["feature Ask: its text is over 4 KiB", "feature: Lint is a command, which cannot run after the plan"]);
  });

  test("own steps are in the flow's steps after their point, numbered from their place (D14)", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const frames = recorder(transport);
    const layer: FlowLayer = {
      ...emptyLayer(),
      flows: {
        feature: {
          ...emptyFlowPatch(),
          own: [
            { id: "o4", point: "afterImplement", kind: { kind: "command", command: "npm run lint" }, name: "Lint", settings: OWN_SETTINGS },
            { id: "o2", point: "afterImplement", kind: { kind: "freshAgent", text: "Check the tests." }, name: "Tests", settings: OWN_SETTINGS },
          ],
        },
      },
    };
    expect(await transport.send(inboxAdd("a", "1-flows-demo", flowsDoc(layer)))).toMatchObject({ ok: true });
    const steps = lastSnapshot(frames).flows["acme/demo"]!.flows[0]!.steps;
    const at = steps.findIndex(({ key }) => key === "implement");
    expect(steps.slice(at, at + 4).map(({ key, number, name }) => [key, number, name])).toEqual([
      ["implement", "7", "Implement, tests first"],
      ["o4", "7a", "Lint"],
      ["o2", "7b", "Tests"],
      ["checks", "8", "Checks"],
    ]);
  });

  test("prompt.get answers the engine's frame beside the editable text (Task 10: `<name>.frame.md`)", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const reply = await transport.send({ type: "prompt.get", req: "p", repo: "acme/demo", flow: "feature", step: "review", which: "main" });
    // No layer sets one: the built-in text, from the default (as the engine's `prompt::view`).
    expect(reply.result).toEqual({ editable: reviewText, frame: reviewFrame, source: "default" });
  });

  test("prompt.get refuses not_found in the engine's own words", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const refusal = async (repo: string, flow: string, step: string, which: "main" | "planReviewer") => {
      const reply = await transport.send({ type: "prompt.get", req: "p", repo, flow, step, which });
      return reply.ok ? null : reply.error;
    };
    expect(await refusal("acme", "feature", "review", "main")).toMatchObject({ code: "not_found", message: "acme is not a repository or @mine" });
    expect(await refusal("acme/demo", "f9", "review", "main")).toMatchObject({ code: "not_found", message: "there is no flow f9" });
    expect(await refusal("acme/demo", "research", "review", "main")).toMatchObject({ code: "not_found", message: "research has no step review" });
    expect(await refusal("acme/demo", "feature", "checks", "main")).toMatchObject({ code: "not_found", message: "step checks of feature has no full prompt" });
    expect(await refusal("acme/demo", "feature", "review", "planReviewer")).toMatchObject({ code: "not_found", message: "step review of feature has no full prompt" });
  });

  test("prompt.get reads the plan reviewer's own key and source, @mine with no below, and an own step's text (as the engine)", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const mine: InboxDoc = {
      kind: "myDefaults",
      flows: {
        ...emptyLayer(),
        flows: {
          feature: { ...emptyFlowPatch(), steps: { plan: { ...emptyPatch(), reviewerPrompt: "Doubt a plan with no test." } } },
          f1: { ...emptyFlowPatch(), name: "Docs only", kind: "code", own: [{ id: "o1", point: "afterImplement", name: "Check", kind: { kind: "freshAgent", text: "Check it." }, settings: { on: true, decides: "automatic", model: null, instructions: null, prompt: "Own words.", runWhen: { kind: "always" }, ifFails: "stop", options: { kind: "none" } } }] },
        },
      },
      at: "2026-10-30T10:00:00.000Z",
      doneAt: null,
      note: null,
    } as InboxDoc;
    expect(await transport.send(inboxAdd("a", "1-myDefaults", mine))).toMatchObject({ ok: true });
    const get = async (repo: string, flow: string, step: string, which: "main" | "planReviewer") => (await transport.send({ type: "prompt.get", req: "p", repo, flow, step, which })).result;
    expect(await get("acme/demo", "feature", "plan", "planReviewer")).toEqual({ editable: "Doubt a plan with no test.", frame: planReviewerFrame, source: "myDefault" });
    expect(await get("@mine", "feature", "plan", "planReviewer")).toEqual({ editable: "Doubt a plan with no test.", frame: planReviewerFrame, source: "myDefault" });
    expect(await get("@mine", "f1", "o1", "main")).toEqual({ editable: "Own words.", frame: "{editable}", source: "myDefault" });
    // Below My defaults: the built-in text.
    const below = await transport.send({ type: "prompt.get", req: "p", repo: "@mine", flow: "feature", step: "plan", which: "planReviewer", below: true } as Request);
    expect(below.result).toEqual({ editable: planReviewerText, frame: planReviewerFrame, source: "default" });
  });

  test("a myDefaults doc sets My defaults, and a repository's bounds read it under its own", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const frames = recorder(transport);
    const doc: InboxDoc = { kind: "myDefaults", workerCeiling: "c2/high", permissionMode: "ask", at: "2026-10-30T10:00:00.000Z", doneAt: null, note: null };
    expect(await transport.send(inboxAdd("a", "1-myDefaults", doc))).toMatchObject({ ok: true });
    const snapshot = lastSnapshot(frames);
    expect([snapshot.myDefaults.workerCeiling, snapshot.myDefaults.permissionMode]).toEqual([
      { value: "c2/high", source: { kind: "myDefault" } },
      { value: "ask", source: { kind: "myDefault" } },
    ]);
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
    agentsAtOnce: 2,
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
    ({ kind: "batchSettings", batch: "b4", agentsAtOnce: null, newItems: null, close: false, at: EMPTY.now, doneAt: null, note: null, ...fields }) as InboxDoc;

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
    await transport.send(inboxAdd("c1", "1793354400000-batchSettings-c1", settings({ agentsAtOnce: 4, newItems: "start" })));
    expect(lastSnapshot(frames).state.workspace.batches["b4"]).toMatchObject({ agentsAtOnce: 4, newItems: "start", state: "open" });
    await transport.send(inboxAdd("c2", "1793354400001-batchSettings-c2", settings({ close: true })));
    const after = lastSnapshot(frames).state;
    expect(after.workspace.batches["b4"]).toMatchObject({ state: "closed", doneAt: EMPTY.now });
    expect(after.items["acme-demo-5"]?.batch).toBe("b4");
    expect(after.items["acme-demo-6"]?.batch).toBeUndefined();
    expect(Object.values(after.items["acme-demo-6"]?.history ?? {})).toEqual(["left batch b4: closed"]);
    // The engine's slice keeps the newest taken batchSettings doc of each batch only.
    expect(transport.inbox().map((entry) => entry.id)).toEqual(["1793354400001-batchSettings-c2"]);
  });

  test("a done batch takes a close only; a closed or unknown one is the engine's note; agents at once outside 1 to 4 is invalid", async () => {
    const transport = new FixtureTransport(state);
    const frames = recorder(transport);
    await transport.send(inboxAdd("d0", "1793354399999-batchSettings-d0", settings({ batch: "b2", close: true, agentsAtOnce: 3 })));
    expect(transport.inbox().find((entry) => entry.id === "1793354399999-batchSettings-d0")?.note).toBe("the batch is done: it takes only close");
    await transport.send(inboxAdd("d1", "1793354400000-batchSettings-d1", settings({ batch: "b2", close: true })));
    expect(lastSnapshot(frames).state.workspace.batches["b2"]).toMatchObject({ state: "closed", doneAt: EMPTY.now });
    expect(lastSnapshot(frames).reports["b2"]).toBeUndefined();
    await transport.send(inboxAdd("d2", "1793354400001-batchSettings-d2", settings({ batch: "b2", close: true })));
    expect(transport.inbox().map((entry) => [entry.id, entry.note])).toEqual([["1793354400001-batchSettings-d2", "no open batch has this id"]]);
    expect(await transport.send(inboxAdd("d3", "1793354400002-batchSettings-d3", settings({ agentsAtOnce: 5 })))).toMatchObject({ ok: false, error: { code: "invalid" } });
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

  test("a settings doc takes rateAskAbove 1 to 999 and usage rules 1 to 100, as the engine's gate", async () => {
    const transport = new FixtureTransport(structuredClone(EMPTY));
    const add = (req: string, fields: Record<string, unknown>) => transport.send(inboxAdd(req, `1793354400000-settings-${req}`, settingsDoc(fields)));
    expect(await add("a0", { rateAskAbove: 0 })).toMatchObject({ ok: false, error: { code: "invalid", message: "rateAskAbove must be 1 to 999, not 0" } });
    expect(await add("a1", { rateAskAbove: 1000 })).toMatchObject({ ok: false, error: { code: "invalid", message: "rateAskAbove must be 1 to 999, not 1000" } });
    expect(await add("a2", { usageRules: { askAbove: 101, holdAbove: 95 } })).toMatchObject({ ok: false, error: { code: "invalid", message: "a usage rule's percent must be 1 to 100, not 101" } });
    expect(await add("a3", { usageRules: { askAbove: null, holdAbove: 90 }, rateAskAbove: 25 })).toMatchObject({ ok: true });
    expect(transport.inbox().find((entry) => entry.kind === "settings")).toMatchObject({ rateAskAbove: 25, doneAt: EMPTY.now });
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
