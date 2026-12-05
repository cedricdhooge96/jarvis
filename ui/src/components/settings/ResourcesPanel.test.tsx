import { render, within } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import "../../index.css";
import type { HostView } from "../../protocol/generated/HostView";
import type { MachineResources } from "../../protocol/generated/MachineResources";
import { LOCAL_HOST } from "../../transport/localHost";
import { unmountAll } from "../test-support";
import { ResourcesPanel } from "./ResourcesPanel";

afterEach(unmountAll);

const NOW = new Date(2026, 9, 30, 10, 0).getTime();
const WORKTREES = "/home/user/src/demo/.claude/worktrees";

/** Board 3.13's three machines: this one read with a thing in each group, build-box read and nearly empty, nas unknown. */
const RESOURCES: MachineResources[] = [
  {
    kind: "known",
    host: "This machine",
    readAt: new Date(2026, 9, 30, 9, 41).toISOString(),
    sessions: [{ item: "acme-demo-31", name: "gh-31", state: "working" }],
    worktrees: [{ item: "acme-demo-12", name: "gh-12", path: `${WORKTREES}/gh-12`, mb: 2300, keptDays: 16 }],
    ports: [{ port: 5173, kind: "devServer", item: "acme-demo-31" }],
    processes: [{ item: "acme-demo-31", name: "gh-31", pid: 48211, program: "node" }],
    docker: "read",
    containers: [{ item: "acme-demo-31", name: "gh-31", container: "demo-db-1", image: "postgres", state: "running" }],
    unnamed: [{ kind: "worktree", path: `${WORKTREES}/gh-7`, mb: 600 }],
    leftovers: [{ item: "acme-demo-18", name: "gh-18", repo: "acme/demo", endedDays: 2, path: `${WORKTREES}/gh-18`, worktreeRead: true, mb: 800, sessions: [], stages: [], processes: [], containers: [] }],
  },
  { kind: "known", host: "build-box", readAt: new Date(2026, 9, 30, 9, 41).toISOString(), sessions: [], worktrees: [], ports: [], processes: [], docker: "absent", containers: [], unnamed: [], leftovers: [] },
  { kind: "unknown", host: "nas", lastRead: new Date(2026, 9, 29, 18, 2).toISOString() },
];

const HOSTS: HostView[] = [
  { ...LOCAL_HOST, room: { diskFreeGb: 120, memoryFreeTenthsGb: 91, low: null, floorTenthsGb: null } },
  { ...LOCAL_HOST, name: "build-box", kind: { type: "ssh", alias: "build-box" }, room: { diskFreeGb: 8, memoryFreeTenthsGb: 52, low: "disk", floorTenthsGb: 100 } },
  { ...LOCAL_HOST, name: "nas", kind: { type: "ssh", alias: "nas" } },
];

const ITEMS = [
  { id: "acme-demo-31", n: 31, title: "Cache the token" },
  { id: "acme-demo-12", n: 12, title: "Retry failed exports" },
  { id: "acme-demo-18", n: 18, title: "Sort the export list" },
];

function renderPanel(over: Partial<Parameters<typeof ResourcesPanel>[0]> = {}) {
  render(<ResourcesPanel resources={RESOURCES} hosts={HOSTS} items={ITEMS} callHolds={[]} now={NOW} {...over} />);
  const machine = (name: string) => document.querySelector<HTMLElement>(`[data-part=resource-machine][data-machine="${name}"]`)!;
  return { panel: document.querySelector<HTMLElement>("[data-part=resources]")!, machine };
}

const labels = (machine: HTMLElement) => [...machine.querySelectorAll("[data-part=group-label]")].map((label) => label.textContent);

test("the panel renders each group of the board, in its order, for each machine the sweep read", () => {
  const { panel, machine } = renderPanel();
  expect(panel.querySelector("[data-part=resources-read]")?.textContent).toBe("Read 09:41 · Jarvis reads each machine again every 15 min");
  expect(labels(machine("This machine"))).toEqual([
    "Sessions · 1",
    "Worktrees · 1 · 2.3 GB",
    "Servers and ports · 1",
    "Processes in worktrees · 1",
    "Containers · 1",
    "Not in Jarvis's record · 1",
    "Leftovers · 1",
  ]);
  const here = machine("This machine");
  expect(within(here).getByText("#31 Cache the token")).toBeTruthy();
  const kept = here.querySelector(`[data-group=worktrees] [data-line="${WORKTREES}/gh-12"]`)!;
  expect([...kept.querySelectorAll("[data-part=chip], [data-part=size], [data-part=path]")].map((part) => part.textContent)).toEqual(["kept · 16 days", "2.3 GB", `${WORKTREES}/gh-12`]);
  expect(here.querySelector("[data-group=unnamed] [data-part=group-note]")?.textContent).toBe("Listed only. Jarvis never removes a thing that its record does not name.");
  expect(here.querySelector("[data-group=leftovers] [data-part=chip]")?.textContent).toBe("ended 2 days ago");
  expect(here.querySelector("[data-part=room]")?.textContent).toBe("Room120 GB free · 9.1 GB memory free");
  // A session at work: board 3.13's cyan word.
  expect(getComputedStyle(here.querySelector("[data-group=sessions] [data-part=word]")!).color).toBe("rgb(79, 216, 255)");
});

test("an empty group says so in the board's words, and a floor's room line is red with its note", () => {
  const { machine } = renderPanel();
  const box = machine("build-box");
  expect([...box.querySelectorAll("[data-part=group-empty]")].map((line) => line.textContent)).toEqual(["None", "None", "None", "None", "Docker is not on this machine.", "Nothing", "Nothing left behind"]);
  expect(getComputedStyle(box.querySelector("[data-part=room-disk]")!).color).toBe("rgb(255, 90, 102)");
  expect(within(box).getByText("Free disk is under the floor (10 GB). New work on build-box waits: DISK FULL. Running work goes on.")).toBeTruthy();
});

test("an unknown machine reads Jarvis cannot reach this machine, on a dashed edge, with no group", () => {
  const { machine } = renderPanel();
  const nas = machine("nas");
  expect(nas.querySelector("[data-part=unreachable]")?.textContent).toBe("Jarvis cannot reach this machine");
  expect(nas.querySelector("[data-part=unknown-detail]")?.textContent).toBe("What Jarvis made on nas is unknown until it answers. Jarvis tries again by itself. Last read: yesterday 18:02.");
  expect(getComputedStyle(nas).borderTopStyle).toBe("dashed");
  expect(labels(nas)).toEqual([]);
});

test("the panel only reports: it holds no button", () => {
  const { panel } = renderPanel();
  expect(within(panel).queryAllByRole("button")).toEqual([]);
});

test("a model call that waits for a model place shows under its machine with MODEL PLACE", () => {
  const { machine } = renderPanel({ callHolds: [{ what: "setup", repo: "acme/site", host: "build-box", reason: "waits for a model place on build-box", wait: "callPlace" }] });
  const calls = machine("build-box").querySelector("[data-group=calls]")!;
  expect(calls.querySelector("[data-part=group-label]")?.textContent).toBe("Model calls · 1");
  expect([...calls.querySelectorAll("[data-part=lead], [data-part=text], [data-part=word]")].map((part) => part.textContent)).toEqual(["setup", "acme/site", "MODEL PLACE"]);
  expect(machine("This machine").querySelector("[data-group=calls]")).toBeNull();
});

test("Fix round 1 (I3): issue 12 of two repositories on one machine are two lines, each with its own key", () => {
  const errors = vi.spyOn(console, "error").mockImplementation(() => {});
  const twelve = (repo: string) => ({ item: `acme-${repo}-12`, name: "gh-12" });
  const machine: MachineResources = {
    kind: "known",
    host: "This machine",
    readAt: new Date(2026, 9, 30, 9, 41).toISOString(),
    sessions: [
      { ...twelve("demo"), state: "working" },
      { ...twelve("api"), state: "working" },
    ],
    worktrees: ["demo", "api"].map((repo) => ({ ...twelve(repo), path: `/home/user/src/${repo}/.claude/worktrees/gh-12`, mb: 100 })),
    ports: [],
    processes: [],
    docker: "read",
    containers: [],
    unnamed: [],
    leftovers: ["demo", "api"].map((repo) => ({ ...twelve(repo), repo: `acme/${repo}`, endedDays: 1, path: null, worktreeRead: true, mb: null, sessions: [], stages: [], processes: [], containers: [] })),
  };
  render(<ResourcesPanel resources={[machine]} hosts={HOSTS} items={[]} callHolds={[]} now={NOW} />);
  for (const group of ["sessions", "worktrees", "leftovers"]) {
    const lines = [...document.querySelectorAll(`[data-group=${group}] [data-line]`)].map((line) => line.getAttribute("data-line"));
    expect(lines, group).toHaveLength(2);
    expect(new Set(lines).size, group).toBe(2);
  }
  expect(errors.mock.calls.filter(([message]) => String(message).includes("same key"))).toEqual([]);
  errors.mockRestore();
});

test("before the first read the panel says so", () => {
  const { panel } = renderPanel({ resources: null });
  expect(panel.textContent).toBe("Jarvis has not read the machines yet.");
});
