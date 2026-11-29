/**
 * A repository's Tie (user-flow P5, D10, P5-R5; the glossary's word): the machines it runs on and their order, the
 * Setup row `machines`, `All` (every ticked machine, in the machines' order) or an `Order` of names. This module
 * edits the value as the user changes it (ticks in the order made, up, down, add, remove) and reads what the snapshot
 * says of each name (gone, unticked) and of each clone (`CloneView`). What a Tie does (which machine starts, which
 * one clones, the hold of an order with no machine) is the engine's rule (P5-C6): nothing here decides it, and no edit
 * ever turns an order into All. Pure: no React, no transport.
 */
import type { CloneState } from "../protocol/generated/CloneState";
import type { CloneView } from "../protocol/generated/CloneView";
import type { HostView } from "../protocol/generated/HostView";
import type { MachineTie } from "../protocol/generated/MachineTie";
import type { RepoView } from "../protocol/generated/RepoView";
import type { CheckMark } from "./mergeCard";

/** The default Tie: every ticked machine. */
export const ALL: MachineTie = { kind: "all" };

/** A Tie that orders machines. */
export type Order = Extract<MachineTie, { kind: "order" }>;

const isText = (value: unknown): value is string => typeof value === "string";

/** The Tie a row's value holds; All for a value that is none (the row's default) or no Tie. */
export function tieOf(value: unknown): MachineTie {
  if (typeof value === "object" && value !== null && "kind" in value && value.kind === "order" && "machines" in value && Array.isArray(value.machines) && value.machines.every(isText)) {
    return { kind: "order", machines: [...value.machines] };
  }
  return ALL;
}

/** `order` with `machine` ticked (added last, so the order is the order of the ticks) or unticked. */
export function ticked(order: readonly string[], machine: string, on: boolean): string[] {
  const rest = order.filter((name) => name !== machine);
  return on ? [...rest, machine] : rest;
}

/** The Tie of a repository's ticks: an order of them; null when none is ticked (the row stays out: All). */
export function tieOfTicks(machines: readonly string[]): Order | null {
  return machines.length === 0 ? null : { kind: "order", machines: [...machines] };
}

/** `tie` with `name` one place up (`-1`) or down (`1`); unchanged at either end. */
export function moved(tie: Order, name: string, by: -1 | 1): Order {
  const from = tie.machines.indexOf(name);
  const to = from + by;
  if (from < 0 || to < 0 || to >= tie.machines.length) {
    return tie;
  }
  const machines = [...tie.machines];
  [machines[from], machines[to]] = [machines[to]!, machines[from]!];
  return { kind: "order", machines };
}

/** `tie` with `name` added last. */
export function added(tie: Order, name: string): Order {
  return { kind: "order", machines: [...tie.machines.filter((each) => each !== name), name] };
}

/** `tie` without `name`: an order still, an empty one too (P5-R5: an order never becomes All by itself). */
export function removed(tie: Order, name: string): Order {
  return { kind: "order", machines: tie.machines.filter((each) => each !== name) };
}

/** What the snapshot says of a name of an order: a machine here and ticked, here and unticked, or gone. */
export type TieMachineState = "here" | "unticked" | "gone";

/** Each name of `tie` with what the snapshot's machines say of it. */
export function tieRows(tie: Order, hosts: readonly Pick<HostView, "name" | "settings">[]): { name: string; state: TieMachineState }[] {
  return tie.machines.map((name) => {
    const host = hosts.find((each) => each.name === name);
    return { name, state: host === undefined ? "gone" : host.settings.agents ? "here" : "unticked" };
  });
}

/** The ticked machines `tie` does not name, in the machines' order: what "+ Add" offers. */
export function machinesToAdd(tie: Order, hosts: readonly Pick<HostView, "name" | "settings">[]): string[] {
  return hosts.filter((host) => host.settings.agents && !tie.machines.includes(host.name)).map((host) => host.name);
}

/** The ticked machines, in their order: an order's start, as All runs today. */
export function tickedMachines(hosts: readonly Pick<HostView, "name" | "settings">[]): string[] {
  return hosts.filter((host) => host.settings.agents).map((host) => host.name);
}

/** One clone's line (D11): its mark, its words, and whether it offers Try again (a failed clone). */
export type CloneLine = { mark: CheckMark; words: string; again: boolean };

/** A clone's line, from the engine's `CloneState`. */
export function cloneLine(state: CloneState): CloneLine {
  switch (state.kind) {
    case "found":
      return { mark: "ok", words: `cloned: ${state.path}`, again: false };
    case "cloning":
      return { mark: "run", words: "cloning…", again: false };
    case "failed":
      return { mark: "bad", words: `clone failed: ${state.reason}`, again: true };
    case "missing":
      // P5-R33: the engine clones only where its Tie asks; a clone it makes reads `cloning`, so `missing` promises none.
      return { mark: "off", words: "not on this machine", again: false };
  }
}

/**
 * The failed clones of `repo` among the connected repositories `repos`, the machines in the engine's order (P5-R39): what
 * an Item held CLONE FAILED offers Try again on, as Settings › Repositories › Machines does.
 */
export function failedClonesOf(repos: readonly RepoView[], repo: string): CloneView[] {
  const wanted = repo.toLowerCase();
  const view = repos.find((each) => each.repo.toLowerCase() === wanted);
  return (view?.clones ?? []).filter((clone) => clone.state.kind === "failed");
}

/** D13's line for a repository the user may not push to. */
export const READ_ONLY_LINE = "read only: Jarvis cannot open a PR here";
