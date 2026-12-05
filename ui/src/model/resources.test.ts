import { describe, expect, test } from "vitest";
import type { CallHold } from "../protocol/generated/CallHold";
import type { HostView } from "../protocol/generated/HostView";
import type { MachineResources } from "../protocol/generated/MachineResources";
import { LOCAL_HOST } from "../transport/localHost";
import { lastReadWords, readWords, resourceRows, sizeWords, type ResourceGroup, type ResourceLine, type ResourceRow } from "./resources";

/** A line's parts without its React key. */
function partsOf({ key, ...parts }: ResourceLine): Omit<ResourceLine, "key"> {
  expect(key).not.toBe("");
  return parts;
}

/** A machine the sweep read with nothing on it: every group empty, Docker read. */
function known(host: string, over: Partial<Extract<MachineResources, { kind: "known" }>> = {}): MachineResources {
  return { kind: "known", host, readAt: "2026-10-30T09:41:00.000Z", sessions: [], worktrees: [], ports: [], processes: [], docker: "read", containers: [], unnamed: [], leftovers: [], ...over };
}

const ITEMS = [
  { id: "acme-demo-31", n: 31, title: "Cache the token" },
  { id: "acme-demo-12", n: 12, title: "Retry failed exports" },
  { id: "acme-demo-18", n: 18, title: "Sort the export list" },
];

const BUILD_BOX: HostView = { ...LOCAL_HOST, name: "build-box", kind: { type: "ssh", alias: "build-box" } };

function groupOf(row: ResourceRow | undefined, kind: ResourceGroup["kind"]): ResourceGroup {
  if (row?.kind !== "known") {
    throw new Error("not a known machine");
  }
  const group = row.groups.find((each) => each.kind === kind);
  if (group === undefined) {
    throw new Error(`no ${kind} group`);
  }
  return group;
}

describe("resourceRows", () => {
  test("an unknown machine reads Jarvis cannot reach this machine", () => {
    const [row] = resourceRows([{ kind: "unknown", host: "nas", lastRead: "2026-10-29T18:02:00.000Z" }]);
    expect(row).toMatchObject({ kind: "unknown", name: "nas", line: "Jarvis cannot reach this machine", lastRead: "2026-10-29T18:02:00.000Z" });
    expect(row?.kind === "unknown" && row.detail).toBe("What Jarvis made on nas is unknown until it answers. Jarvis tries again by itself.");
  });

  test("an unknown machine the sweep never read has no last read, and one the record names with no machine has a name", () => {
    const [never, nameless] = resourceRows([
      { kind: "unknown", host: "nas" },
      { kind: "unknown", host: null },
    ]);
    expect(never).toMatchObject({ kind: "unknown", lastRead: null });
    expect(nameless).toMatchObject({ kind: "unknown", name: "A machine the record does not name" });
  });

  test("the groups come in the board's order, each with its count", () => {
    const [row] = resourceRows([known("This machine")]);
    expect(row?.kind === "known" && row.groups.map((group) => group.label)).toEqual([
      "Sessions · 0",
      "Worktrees · 0",
      "Servers and ports · 0",
      "Processes in worktrees · 0",
      "Containers · 0",
      "Not in Jarvis's record · 0",
      "Leftovers · 0",
    ]);
    expect(row?.kind === "known" && row.groups.map((group) => group.empty)).toEqual(["None", "None", "None", "None", "None", "Nothing", "Nothing left behind"]);
  });

  test("a session row names its worktree, its Item and its state, working in the working tone", () => {
    const [row] = resourceRows([known("This machine", { sessions: [{ item: "acme-demo-31", name: "gh-31", state: "working" }, { item: "acme-demo-12", name: "gh-12", state: "stopped" }] })], { items: ITEMS });
    expect(groupOf(row, "sessions").lines).toEqual([
      { key: "acme-demo-31", lead: "gh-31", text: "#31 Cache the token", word: { text: "working", tone: "working" } },
      { key: "acme-demo-12", lead: "gh-12", text: "#12 Retry failed exports", word: { text: "stopped", tone: "idle" } },
    ]);
  });

  test("a kept worktree shows its size and age", () => {
    const [row] = resourceRows(
      [
        known("This machine", {
          worktrees: [
            { item: "acme-demo-31", name: "gh-31", path: "/home/user/src/demo/.claude/worktrees/gh-31", mb: 1400 },
            { item: "acme-demo-12", name: "gh-12", path: "/home/user/src/demo/.claude/worktrees/gh-12", mb: 2300, keptDays: 16 },
          ],
        }),
      ],
      { items: ITEMS },
    );
    const worktrees = groupOf(row, "worktrees");
    expect(worktrees.label).toBe("Worktrees · 2 · 3.7 GB");
    expect(worktrees.lines[1]).toEqual({ key: "/home/user/src/demo/.claude/worktrees/gh-12", text: "#12 Retry failed exports", chip: "kept · 16 days", size: "2.3 GB", path: "/home/user/src/demo/.claude/worktrees/gh-12" });
    expect(worktrees.lines[0]).not.toHaveProperty("chip");
  });

  test("a thing not in the record is listed under its own heading, with the note that Jarvis never removes it", () => {
    const [row] = resourceRows([
      known("This machine", {
        worktrees: [{ item: "acme-demo-31", name: "gh-31", path: "/home/user/src/demo/.claude/worktrees/gh-31", mb: 1400 }],
        unnamed: [
          { kind: "worktree", path: "/home/user/src/demo/.claude/worktrees/gh-7", mb: 600 },
          { kind: "session", name: "gh-7", state: "stopped" },
          { kind: "stage", folder: "gh-7-plan", mb: 3 },
          { kind: "process", pid: 4821, program: "node", path: "/home/user/src/demo/.claude/worktrees/gh-7" },
          { kind: "container", container: "demo-db-7", path: "/home/user/src/demo/.claude/worktrees/gh-7" },
        ],
      }),
    ]);
    // Not among the record's worktrees.
    expect(groupOf(row, "worktrees").lines.map((line) => line.text)).toEqual(["gh-31"]);
    const unnamed = groupOf(row, "unnamed");
    expect(unnamed.label).toBe("Not in Jarvis's record · 5");
    expect(unnamed.note).toBe("Listed only. Jarvis never removes a thing that its record does not name.");
    expect(unnamed.lines.map(partsOf)).toEqual([
      { text: "A worktree", size: "0.6 GB", path: "/home/user/src/demo/.claude/worktrees/gh-7" },
      { text: "A session", name: "gh-7", word: { text: "stopped", tone: "idle" } },
      { text: "A stage folder", name: "gh-7-plan", size: "3 MB" },
      { lead: "pid 4821", text: "node", path: "/home/user/src/demo/.claude/worktrees/gh-7" },
      { text: "A container", name: "demo-db-7", path: "/home/user/src/demo/.claude/worktrees/gh-7" },
    ]);
  });

  test("nothing not in the record: no note", () => {
    const [row] = resourceRows([known("This machine")]);
    expect(groupOf(row, "unnamed").note).toBeNull();
  });

  test("ports, processes and containers name their worktree and Item", () => {
    const [row] = resourceRows(
      [
        known("This machine", {
          ports: [{ port: 5173, kind: "devServer", item: "acme-demo-31" }, { port: 5180, kind: "qaServer" }],
          processes: [{ item: "acme-demo-31", name: "gh-31", pid: 48211, program: "node" }],
          containers: [
            { item: "acme-demo-31", name: "gh-31", container: "demo-db-1", image: "postgres", state: "running" },
            { item: "acme-demo-31", name: "gh-31", container: "demo-cache-1", image: "", state: null },
          ],
        }),
      ],
      { items: ITEMS },
    );
    expect(groupOf(row, "ports").lines.map(partsOf)).toEqual([
      { lead: "port 5173", text: "dev server", aside: "#31" },
      { lead: "port 5180", text: "QA server" },
    ]);
    expect(groupOf(row, "processes").lines.map(partsOf)).toEqual([{ lead: "pid 48211", text: "node", aside: "gh-31 · #31" }]);
    // Board 3.13: the name, its image muted, its worktree and Item, its state; an image or a state Docker did not say is left out.
    expect(groupOf(row, "containers").lines.map(partsOf)).toEqual([
      { text: "demo-db-1", face: "mono", note: "postgres", aside: "gh-31 · #31", word: { text: "running", tone: "idle" } },
      { text: "demo-cache-1", face: "mono", aside: "gh-31 · #31" },
    ]);
  });

  test("what was not read says not read, never none", () => {
    const [row] = resourceRows([known("Windows box", { sessions: null, processes: null, docker: "unread" })]);
    for (const kind of ["sessions", "processes", "containers"] as const) {
      expect(groupOf(row, kind)).toMatchObject({ lines: [], empty: "Not read" });
    }
    expect(groupOf(row, "sessions").label).toBe("Sessions");
    const [noClone] = resourceRows([known("bare", { sessions: null, docker: "noClone" })]);
    expect(groupOf(noClone, "containers").empty).toBe("Not read");
  });

  test("Docker not on the machine says so", () => {
    const [row] = resourceRows([known("build-box", { docker: "absent" })]);
    expect(groupOf(row, "containers")).toMatchObject({ label: "Containers · 0", empty: "Docker is not on this machine." });
  });

  test("a leftover shows how long ago its Item ended, its size, its worktree and what else the machine holds of it", () => {
    const leftover = { item: "acme-demo-18", name: "gh-18", repo: "acme/demo", endedDays: 2, path: "/home/user/src/demo/.claude/worktrees/gh-18", worktreeRead: true, mb: 800, sessions: [], stages: [], processes: [], containers: [] };
    const [row] = resourceRows(
      [
        known("This machine", {
          leftovers: [
            leftover,
            { ...leftover, item: "acme-demo-19", name: "gh-19", endedDays: null, path: null, mb: null, sessions: ["job-1", "job-2"], stages: ["gh-19-plan"], processes: null, containers: null },
            { ...leftover, item: "acme-demo-20", name: "gh-20", endedDays: 0, path: null, worktreeRead: false, mb: null, sessions: null },
          ],
        }),
      ],
      { items: ITEMS },
    );
    const leftovers = groupOf(row, "leftovers");
    expect(leftovers.label).toBe("Leftovers · 3");
    expect(leftovers.note).toBe("The record names these, and their item ended.");
    expect(leftovers.lines.map(partsOf)).toEqual([
      { text: "#18 Sort the export list", chip: "ended 2 days ago", size: "0.8 GB", path: "/home/user/src/demo/.claude/worktrees/gh-18" },
      // Its Item left the state: the worktree's name stands for it.
      { text: "gh-19", chip: "ended", detail: "no worktree · 2 sessions · 1 stage folder · processes not read · containers not read" },
      { text: "gh-20", chip: "ended today", detail: "worktree not read · sessions not read" },
    ]);
  });

  test("a machine's model calls that wait for a place are listed with the MODEL PLACE word, after its sessions", () => {
    const holds: CallHold[] = [
      { what: "setup", repo: "acme/demo", host: "build-box", reason: "waits for a model place on build-box", wait: "callPlace" },
      { what: "draft", repo: "acme/api", request: "req-7", host: "build-box", reason: "waits for a model place on build-box", wait: "callPlace" },
      // The machine is the hold's `host`, never read from its reason (Ruling R18).
      { what: "setup", repo: "acme/site", host: "This machine", reason: "another reason", wait: "callPlace" },
    ];
    const [here, box] = resourceRows([known("This machine"), known("build-box")], { callHolds: holds });
    const calls = groupOf(box, "calls");
    expect(calls.label).toBe("Model calls · 2");
    expect(calls.lines.map(partsOf)).toEqual([
      { lead: "setup", text: "acme/demo", word: { text: "MODEL PLACE", tone: "held" } },
      { lead: "draft", text: "acme/api", word: { text: "MODEL PLACE", tone: "held" } },
    ]);
    expect(groupOf(here, "calls").lines).toHaveLength(1);
    expect(here?.kind === "known" && here.groups.map((group) => group.kind).slice(0, 2)).toEqual(["sessions", "calls"]);
  });

  test("Fix round 1 (I3): two repositories' Workers of one number on one machine get keys of their own", () => {
    const twelve = (repo: string) => ({ item: `acme-${repo}-12`, name: "gh-12" });
    const [row] = resourceRows([
      known("This machine", {
        sessions: [
          { ...twelve("demo"), state: "working" },
          { ...twelve("api"), state: "working" },
          // A second row of one Item: its key is still its own.
          { ...twelve("api"), state: "stopped" },
        ],
        worktrees: ["demo", "api"].map((repo) => ({ ...twelve(repo), path: `/home/user/src/${repo}/.claude/worktrees/gh-12`, mb: 100 })),
        leftovers: ["demo", "api"].map((repo) => ({ ...twelve(repo), repo: `acme/${repo}`, endedDays: 1, path: null, worktreeRead: true, mb: null, sessions: [], stages: [], processes: [], containers: [] })),
      }),
    ]);
    expect(groupOf(row, "sessions").lines.map((line) => line.key)).toEqual(["acme-demo-12", "acme-api-12", "acme-api-12~2"]);
    expect(groupOf(row, "worktrees").lines.map((line) => line.key)).toEqual(["/home/user/src/demo/.claude/worktrees/gh-12", "/home/user/src/api/.claude/worktrees/gh-12"]);
    expect(groupOf(row, "leftovers").lines.map((line) => line.key)).toEqual(["acme-demo-12", "acme-api-12"]);
  });

  test("a machine with no model call waiting has no model call group", () => {
    const [row] = resourceRows([known("This machine")], { callHolds: [] });
    expect(row?.kind === "known" && row.groups.some((group) => group.kind === "calls")).toBe(false);
  });

  test("each machine carries its place and its room from its host view, in the panel's order", () => {
    const hosts: HostView[] = [
      { ...LOCAL_HOST, room: { diskFreeGb: 120, memoryFreeTenthsGb: 91, low: null, floorTenthsGb: null } },
      { ...BUILD_BOX, room: { diskFreeGb: 8, memoryFreeTenthsGb: 52, low: "disk", floorTenthsGb: 100 } },
    ];
    const rows = resourceRows([known("This machine"), known("build-box"), known("gone")], { hosts });
    expect(rows.map((row) => [row.name, row.platform])).toEqual([
      ["This machine", "Local"],
      ["build-box", "SSH"],
      ["gone", null],
    ]);
    expect(rows[1]?.room).toEqual({ disk: "8 GB free", memory: "5.2 GB memory free", low: "disk", note: "Free disk is under the floor (10 GB). New work on build-box waits: DISK FULL. Running work goes on." });
    expect(rows[2]?.room).toBeNull();
  });
});

describe("words", () => {
  test("sizes: MB under 100 MB, else GB with one decimal", () => {
    expect([sizeWords(3), sizeWords(99), sizeWords(600), sizeWords(1400), sizeWords(12_345), sizeWords(null)]).toEqual(["3 MB", "99 MB", "0.6 GB", "1.4 GB", "12.3 GB", "size not read"]);
  });

  test("the read line names the newest read, and none before the first", () => {
    const resources: MachineResources[] = [known("a", { readAt: "2026-10-30T09:41:00.000Z" }), known("b", { readAt: "2026-10-30T09:40:00.000Z" }), { kind: "unknown", host: "c" }];
    expect(readWords(resources)).toMatch(/^Read \d\d:\d\d · Jarvis reads each machine again every 15 min$/);
    expect(readWords([{ kind: "unknown", host: "c" }])).toBe("Not read yet · Jarvis reads each machine again every 15 min");
  });

  test("a last read names its day: today's clock, yesterday, or the weekday or date", () => {
    const now = new Date(2026, 9, 30, 10, 0).getTime();
    expect(lastReadWords(new Date(2026, 9, 30, 8, 5).toISOString(), now)).toBe("Last read: 08:05.");
    expect(lastReadWords(new Date(2026, 9, 29, 18, 2).toISOString(), now)).toBe("Last read: yesterday 18:02.");
    expect(lastReadWords(null, now)).toBe("Not read yet.");
  });
});
