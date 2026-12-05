/**
 * The resource panel (bounded resources, Task 14; board 3.13, Settings › Machines › Resources): what Jarvis made on
 * each machine and what the sweep finds there, from the snapshot's `resources` (`MachineResources`, Task 13), in the
 * board's groups and order, with each machine's room line (`HostView.room`, never read from `resources`; `room.ts`,
 * shared with the machine cards) and the model calls of no Item that wait for a model place there (the snapshot's
 * `callHolds`, by their `host`, Ruling R11). It only reports: nothing here removes a thing. What was not read is "Not
 * read", never none. A line's key is unique in its group: an Item id or a path, never a Worker's name, which repeats
 * across repositories (`gh-12` of two repositories on one machine). Pure: no React, no transport.
 */
import type { CallHold } from "../protocol/generated/CallHold";
import type { HostView } from "../protocol/generated/HostView";
import type { ItemNumber } from "../protocol/generated/ItemNumber";
import type { MachineResources } from "../protocol/generated/MachineResources";
import type { PortKind } from "../protocol/generated/PortKind";
import type { ResourceLeftover } from "../protocol/generated/ResourceLeftover";
import type { Timestamp } from "../protocol/generated/Timestamp";
import type { UnnamedResource } from "../protocol/generated/UnnamedResource";
import { heldWord } from "./held";
import { roomOf, type RoomLineView } from "./room";
import { clockTime, historyTime } from "./time";

/** How the sweep's own pace reads on the panel's head (the engine's `SWEEP_EVERY`, 15 minutes). */
const EVERY = "Jarvis reads each machine again every 15 min";

/** What a group or a machine shows for a thing the sweep did not read: unknown, never none. */
export const NOT_READ = "Not read";

/** An unknown machine's red line (board 3.13's nas). */
export const CANNOT_REACH = "Jarvis cannot reach this machine";

/** The name a record with no machine stands under (one stored before user-flow P3 Task 7 whose clone no read holds). */
const NO_MACHINE = "A machine the record does not name";

/** The machine's kind as the panel's chip says it (board 3.13: Local, SSH; WSL beside them). */
const PLATFORM: Readonly<Record<HostView["kind"]["type"], string>> = { local: "Local", wsl: "WSL", ssh: "SSH" };

/** What a setup serves on a port, as board 3.13 says it. */
const SERVER: Readonly<Record<PortKind, string>> = { devServer: "dev server", qaServer: "QA server" };

/** One line of a group: the board's ruled row. Every part but `key` and `text` is left out when it says nothing. */
export type ResourceLine = {
  key: string;
  /** Mono, before the words: a worktree's name, "port 5173", "pid 48211", "setup". */
  lead?: string;
  /** Its words: the Item ("#31 Cache the token"), a program, "A worktree". */
  text: string;
  /** `mono`: the words are a name a machine gave (a container). */
  face?: "mono";
  /** Muted, right after the words: a container's image. */
  note?: string;
  /** Mono, right after the words: a session's or a stage folder's name. */
  name?: string;
  /** A chip after the words: "kept · 16 days", "ended 2 days ago". */
  chip?: string;
  /** Its size, mono: "1.4 GB". */
  size?: string;
  /** Muted, at the line's end: "#40", "gh-40 · #40". */
  aside?: string;
  /** A state word at the line's end, in its tone: a session's `working` (cyan), MODEL PLACE (held). */
  word?: { text: string; tone: "working" | "held" | "idle" };
  /** A folder under the line, mono and muted. */
  path?: string;
  /** A muted line under it: what else the machine holds of a leftover. */
  detail?: string;
};

/** The groups, in the board's order; `calls` (the model calls that wait, Ruling R11) only where one waits. */
export type ResourceGroupKind = "sessions" | "calls" | "worktrees" | "ports" | "processes" | "containers" | "unnamed" | "leftovers";

export type ResourceGroup = {
  kind: ResourceGroupKind;
  /** Its caption: "Worktrees · 3 · 4.6 GB"; with no count when it was not read. */
  label: string;
  lines: ResourceLine[];
  /** What it says with no line: "None", "Nothing left behind", "Not read", "Docker is not on this machine." */
  empty: string;
  /** A muted line under its lines (the unnamed and the leftovers), none while it has none. */
  note: string | null;
};

type MachineHead = {
  /** The machine's name, its `data-machine`. */
  name: string;
  /** Its kind's chip (Local, SSH, WSL); none for a machine no longer listed. */
  platform: string | null;
  /** Its room line; none for a machine no longer listed, and on an unknown machine with no read. */
  room: RoomLineView | null;
};

/** One machine of the panel: read, with its groups; or unknown (board 3.13's nas). */
export type ResourceRow =
  | (MachineHead & { kind: "known"; groups: ResourceGroup[] })
  | (MachineHead & {
      kind: "unknown";
      /** "Jarvis cannot reach this machine", red. */
      line: string;
      /** What it means: what Jarvis made there is unknown, never absent. */
      detail: string;
      /** When the sweep last read it, for `lastReadWords`; none when it never did. */
      lastRead: Timestamp | null;
    });

/** An Item as the panel names it: its number and title. */
export type ResourceItem = { id: string; n: ItemNumber; title: string };

export type ResourceFacts = {
  /** The snapshot's hosts: each machine's kind and room. */
  hosts?: readonly Pick<HostView, "name" | "kind" | "room">[];
  /** The Items, for their numbers and titles. */
  items?: readonly ResourceItem[];
  /** The snapshot's `callHolds`. */
  callHolds?: readonly CallHold[];
};

/** A size in MB (10^6 bytes) as the board says it: "3 MB" under 100 MB, else GB (10^9 bytes) with one decimal, "1.4 GB". */
export function sizeWords(mb: number | null): string {
  if (mb === null) {
    return "size not read";
  }
  return mb < 100 ? `${mb} MB` : `${(mb / 1000).toFixed(1)} GB`;
}

/** Whole days: "1 day", "16 days". */
function days(count: number): string {
  return count === 1 ? "1 day" : `${count} days`;
}

/** A count of a thing: "1 session", "2 sessions". */
function count(n: number, one: string, many: string): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** A group's caption: its name and count, or its name alone when it was not read. */
function caption(name: string, lines: readonly unknown[] | null): string {
  return lines === null ? name : `${name} · ${lines.length}`;
}

/** The panel's head line: the newest read and the sweep's pace (board 3.13: "Read 09:41 · Jarvis reads each machine again every 15 min"). */
export function readWords(resources: readonly MachineResources[]): string {
  const reads = resources.flatMap((machine) => (machine.kind === "known" ? [machine.readAt] : []));
  const newest = reads.reduce<string | null>((was, at) => (was === null || Date.parse(at) > Date.parse(was) ? at : was), null);
  return `${newest === null ? "Not read yet" : `Read ${clockTime(newest)}`} · ${EVERY}`;
}

/** When an unknown machine was last read, by its day (board 3.13: "Last read: yesterday 18:02."). */
export function lastReadWords(at: Timestamp | null, now: number): string {
  if (at === null) {
    return "Not read yet.";
  }
  const dayOf = (date: Date) => date.toLocaleDateString("en-CA");
  const yesterday = new Date(now);
  yesterday.setDate(yesterday.getDate() - 1);
  const read = new Date(at);
  if (dayOf(read) === dayOf(yesterday)) {
    return `Last read: yesterday ${clockTime(at)}.`;
  }
  return `Last read: ${historyTime(at, now)}.`;
}

/** Leaves out the parts that say nothing, so a line holds only what it shows. */
function line(parts: ResourceLine): ResourceLine {
  return Object.fromEntries(Object.entries(parts).filter(([, value]) => value !== undefined)) as ResourceLine;
}

/** The group's lines with each key once: a second line of the same key (two sessions of one Item) gets "~2". */
function keyed(lines: readonly ResourceLine[]): ResourceLine[] {
  const seen = new Map<string, number>();
  return lines.map((each) => {
    const times = (seen.get(each.key) ?? 0) + 1;
    seen.set(each.key, times);
    return times === 1 ? each : { ...each, key: `${each.key}~${times}` };
  });
}

/** A session's state word: `working` in the working tone, any other muted; none when the row named none. */
function stateWord(state: string | null): ResourceLine["word"] {
  return state === null ? undefined : { text: state, tone: state === "working" ? "working" : "idle" };
}

/** The lines of what the record does not name: listed only. */
function unnamedLine(thing: UnnamedResource, index: number): ResourceLine {
  const key = `${thing.kind}-${index}`;
  switch (thing.kind) {
    case "session":
      return line({ key, text: "A session", name: thing.name, word: stateWord(thing.state) });
    case "worktree":
      return line({ key, text: "A worktree", size: sizeWords(thing.mb), path: thing.path });
    case "stage":
      return line({ key, text: "A stage folder", name: thing.folder, size: sizeWords(thing.mb) });
    case "process":
      return line({ key, lead: `pid ${thing.pid}`, text: thing.program, path: thing.path });
    case "container":
      return line({ key, text: "A container", name: thing.container, path: thing.path });
  }
}

/** What else the machine holds of a leftover, and what was not read: "no worktree · 2 sessions · processes not read". */
function leftoverDetail(leftover: ResourceLeftover): string | undefined {
  const parts = [
    leftover.path !== null ? null : leftover.worktreeRead ? "no worktree" : "worktree not read",
    leftover.sessions === null ? "sessions not read" : leftover.sessions.length > 0 ? count(leftover.sessions.length, "session", "sessions") : null,
    leftover.stages.length > 0 ? count(leftover.stages.length, "stage folder", "stage folders") : null,
    leftover.processes === null ? "processes not read" : leftover.processes.length > 0 ? count(leftover.processes.length, "process", "processes") : null,
    leftover.containers === null ? "containers not read" : leftover.containers.length > 0 ? count(leftover.containers.length, "container", "containers") : null,
  ].filter((part) => part !== null);
  return parts.length === 0 ? undefined : parts.join(" · ");
}

/** "ended 2 days ago", "ended today"; "ended" when its Item left the state. */
function endedWords(endedDays: number | null): string {
  if (endedDays === null) {
    return "ended";
  }
  return endedDays === 0 ? "ended today" : `ended ${days(endedDays)} ago`;
}

function knownGroups(machine: Extract<MachineResources, { kind: "known" }>, name: string, facts: ResourceFacts): ResourceGroup[] {
  const items = new Map((facts.items ?? []).map((item) => [item.id, item]));
  const number = (id: string) => {
    const item = items.get(id);
    return item === undefined ? null : `#${String(item.n)}`;
  };
  // An Item gone from the state: the worktree's name stands for it.
  const title = (id: string, worktree: string) => {
    const item = items.get(id);
    return item === undefined ? worktree : `#${String(item.n)} ${item.title}`;
  };
  const where = (worktree: string, id: string) => [worktree, number(id)].filter((part) => part !== null).join(" · ");

  const sessions = machine.sessions;
  const calls = (facts.callHolds ?? []).filter((hold) => hold.host === name);
  const measured = machine.worktrees.flatMap((worktree) => (worktree.mb === null ? [] : [worktree.mb]));
  const total = measured.length === 0 ? "" : ` · ${sizeWords(measured.reduce((sum, mb) => sum + mb, 0))}`;
  const containersRead = machine.docker === "read" || machine.docker === "absent";

  const groups: ResourceGroup[] = [
    {
      kind: "sessions",
      label: caption("Sessions", sessions),
      lines: (sessions ?? []).map((session) => line({ key: session.item, lead: session.name, text: title(session.item, session.name), word: stateWord(session.state) })),
      empty: sessions === null ? NOT_READ : "None",
      note: null,
    },
  ];
  if (calls.length > 0) {
    groups.push({
      kind: "calls",
      label: caption("Model calls", calls),
      lines: calls.map((hold, index) => line({ key: `${hold.what}-${hold.repo}-${hold.request ?? index}`, lead: hold.what, text: hold.repo, word: { text: heldWord(hold.wait), tone: "held" } })),
      empty: "None",
      note: null,
    });
  }
  groups.push(
    {
      kind: "worktrees",
      label: `${caption("Worktrees", machine.worktrees)}${total}`,
      lines: machine.worktrees.map((worktree) =>
        line({ key: worktree.path, text: title(worktree.item, worktree.name), chip: worktree.keptDays === undefined ? undefined : `kept · ${days(worktree.keptDays)}`, size: sizeWords(worktree.mb), path: worktree.path }),
      ),
      empty: "None",
      note: null,
    },
    {
      kind: "ports",
      label: caption("Servers and ports", machine.ports),
      lines: machine.ports.map((port) => line({ key: String(port.port), lead: `port ${port.port}`, text: SERVER[port.kind], aside: port.item === undefined ? undefined : (number(port.item) ?? port.item) })),
      empty: "None",
      note: null,
    },
    {
      kind: "processes",
      label: caption("Processes in worktrees", machine.processes),
      lines: (machine.processes ?? []).map((process) => line({ key: String(process.pid), lead: `pid ${process.pid}`, text: process.program, aside: where(process.name, process.item) })),
      empty: machine.processes === null ? NOT_READ : "None",
      note: null,
    },
    {
      kind: "containers",
      label: caption("Containers", containersRead ? machine.containers : null),
      lines: machine.containers.map((container) =>
        line({
          key: container.container,
          text: container.container,
          face: "mono",
          note: container.image === "" ? undefined : container.image,
          aside: where(container.name, container.item),
          word: container.state === null ? undefined : { text: container.state, tone: "idle" },
        }),
      ),
      empty: !containersRead ? NOT_READ : machine.docker === "absent" ? "Docker is not on this machine." : "None",
      note: null,
    },
    {
      kind: "unnamed",
      label: caption("Not in Jarvis's record", machine.unnamed),
      lines: machine.unnamed.map(unnamedLine),
      empty: "Nothing",
      note: machine.unnamed.length === 0 ? null : "Listed only. Jarvis never removes a thing that its record does not name.",
    },
    {
      kind: "leftovers",
      label: caption("Leftovers", machine.leftovers),
      lines: machine.leftovers.map((leftover) =>
        line({
          key: leftover.item,
          text: title(leftover.item, leftover.name),
          chip: endedWords(leftover.endedDays),
          size: leftover.mb === null ? undefined : sizeWords(leftover.mb),
          path: leftover.path ?? undefined,
          detail: leftoverDetail(leftover),
        }),
      ),
      empty: "Nothing left behind",
      note: machine.leftovers.length === 0 ? null : "The record names these, and their item ended.",
    },
  );
  return groups.map((group) => ({ ...group, lines: keyed(group.lines) }));
}

/**
 * The panel's machines, in the snapshot's order (each machine in host order, then each machine a record names that
 * is no longer listed): a read machine with its groups, an unknown one with "Jarvis cannot reach this machine".
 */
export function resourceRows(resources: readonly MachineResources[], facts: ResourceFacts = {}): readonly ResourceRow[] {
  const hosts = new Map((facts.hosts ?? []).map((host) => [host.name, host]));
  return resources.map((machine): ResourceRow => {
    const name = machine.host ?? NO_MACHINE;
    const host = machine.host === null ? undefined : hosts.get(machine.host);
    const platform = host === undefined ? null : PLATFORM[host.kind.type];
    if (machine.kind === "unknown") {
      return {
        kind: "unknown",
        name,
        platform,
        // Board 3.13 draws no room line on a machine Jarvis cannot reach: only a read it still holds shows.
        room: host?.room === undefined ? null : roomOf(host.room, name),
        line: CANNOT_REACH,
        detail: `What Jarvis made on ${name} is unknown until it answers. Jarvis tries again by itself.`,
        lastRead: machine.lastRead ?? null,
      };
    }
    return { kind: "known", name, platform, room: host === undefined ? null : roomOf(host.room, name), groups: knownGroups(machine, name, facts) };
  });
}
