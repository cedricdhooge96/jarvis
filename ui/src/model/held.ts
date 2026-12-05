/*
 * Why the engine holds an Item's start (board 0.1's HELD + reason, Rulings 2-R11 and R43; board P1-A's HELD · SETUP):
 * the engine's own fact, `itemViews[id].waits` (the reason "What holds work now" lists, `dispatch::holds_now`), never a
 * reading of the `next` line. `waitsForTheSetup` still reads the setup's line for the setup card's own words.
 */
import linesJson from "../../../fixtures/hud-lines.json" with { type: "json" };
import type { ItemId } from "../protocol/generated/ItemId";
import type { ItemView } from "../protocol/generated/ItemView";
import type { StartWait } from "../protocol/generated/StartWait";
import type { StoredItem } from "./types";

/**
 * What holds a start, in board 0.1's words (Ruling R43): no free machine (a machine full or down; issue #35: a machine's
 * agents at once is the one limit, so BATCH FULL went), a usage rule (the Usage card, its No, the hold rule), the pause, or the repository's Setup. User-flow P5
 * adds four words board 0.1 does not list: AGENTS OFF (the Item's machines are not ticked, "agents may not run on
 * <machine>", P5-C6), TWO ACCOUNTS (two ticked machines are signed in to two GitHub accounts, P5-C7), CLONING
 * (its repository's clone is made on the machine its Tie starts it on, D10, final review I2) and CLONE FAILED (its
 * clone on that machine failed and waits for Try again, P5-R39). Issue #30 adds OTHER PERSON: an In Review Item whose
 * open work is assigned to other people waits on them (its line names them). A free machine lifts
 * none of them, so none is NO FREE MACHINE. A Tie with no machine up is the engine's `machineDown`: NO FREE MACHINE.
 * Issue #83 adds QA PORT, on no board: an Item at QA that waits for its turn on the fixed QA port (`waitsForQaPort`).
 * Bounded resources adds board 0.1's DISK FULL and LOW MEMORY (approved 4 Dec): the Item's machine has its free disk or
 * memory under the floor, so new work there waits (its line names the machine) and running work goes on; and BUILD PLACE
 * and MODEL PLACE: every build place (checks, own commands, automated QA runs, busy Workers) or every model place
 * (one-shot model calls) of the Item's machine is in use, so its build or call waits (its line names the machine).
 */
export type HeldReason =
  | "NO FREE MACHINE"
  | "AGENTS OFF"
  | "TWO ACCOUNTS"
  | "CLONING"
  | "CLONE FAILED"
  | "USAGE"
  | "PAUSED"
  | "SETUP"
  | "OTHER PERSON"
  | "QA PORT"
  | "DISK FULL"
  | "LOW MEMORY"
  | "BUILD PLACE"
  | "MODEL PLACE";

const WORDS: Readonly<Record<StartWait, HeldReason>> = {
  agent: "NO FREE MACHINE",
  machineDown: "NO FREE MACHINE",
  unticked: "AGENTS OFF",
  otherAccount: "TWO ACCOUNTS",
  cloning: "CLONING",
  // P5-R39: its clone failed and waits for Try again (the line says where and why).
  cloneFailed: "CLONE FAILED",
  usage: "USAGE",
  paused: "PAUSED",
  setup: "SETUP",
  // Issue #30: its open work is another person's; the line names who and what ends the wait.
  person: "OTHER PERSON",
  // Bounded resources: its machine's free disk or memory is under the floor (the line names the machine).
  disk: "DISK FULL",
  memory: "LOW MEMORY",
  // Bounded resources: every build or model place of its machine is in use (the line names the machine).
  buildPlace: "BUILD PLACE",
  callPlace: "MODEL PLACE",
};

/** The holds of a machine's room and places: the engine holds an Item's new work there, whether the Item runs or not. */
const MACHINE_HOLDS: ReadonlySet<HeldReason> = new Set<HeldReason>(["DISK FULL", "LOW MEMORY", "BUILD PLACE", "MODEL PLACE"]);

/**
 * Whether `reason` is a hold for a machine's room (DISK FULL, LOW MEMORY) or its places (BUILD PLACE, MODEL PLACE): the
 * engine holds new work, running or not.
 */
export function isMachineHold(reason: HeldReason | null): reason is "DISK FULL" | "LOW MEMORY" | "BUILD PLACE" | "MODEL PLACE" {
  return reason !== null && MACHINE_HOLDS.has(reason);
}

/** The board's short word for the engine's reason `wait` (a cell's HELD reason, a line of "What holds work now"). */
export function heldWord(wait: StartWait): HeldReason {
  return WORDS[wait];
}

/**
 * Whether `next` is the engine's line of an Item that waits at QA for its turn on the fixed QA port (issue #83,
 * `qa_port::waits_next`): the engine hands the port on by itself, so the Item is held, not blocked.
 */
export function waitsForQaPort(next: string | null | undefined): boolean {
  return next?.startsWith(linesJson.waitsForTheQaPort) ?? false;
}

/** Whether `next` is the engine's line of an Item whose repository's Setup is not confirmed (`dispatch::Held::Setup`): the whole line. */
export function waitsForTheSetup(next: string): boolean {
  return next === linesJson.waitsForTheSetup;
}

/** Item `id`'s hold as the snapshot's `itemViews` carries it (`waits`), to spread on its stored Item; none when nothing holds it. */
export function waitsOf(itemViews: Partial<Record<ItemId, Pick<ItemView, "waits">>> | undefined, id: ItemId): Pick<StoredItem, "waits"> {
  const waits = itemViews?.[id]?.waits;
  return waits === undefined ? {} : { waits };
}

/**
 * R11 and R43, from the engine's hold (`waits`, its `itemViews` fact): the board's word for why its start waits; null
 * when nothing the engine lists holds it. A parked Item holds nothing: the engine neither starts nor holds it.
 */
export function heldReason(item: Pick<StoredItem, "id" | "waits">, parked: ReadonlySet<ItemId>): HeldReason | null {
  if (parked.has(item.id) || item.waits === undefined) {
    return null;
  }
  return heldWord(item.waits);
}
