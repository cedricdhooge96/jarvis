import { describe, expect, test } from "vitest";
import type { ItemId } from "../protocol/generated/ItemId";
import type { StartWait } from "../protocol/generated/StartWait";
import { heldReason, heldWord, isMachineHold, waitsOf } from "./held";

const NONE: ReadonlySet<ItemId> = new Set();

const item = (waits?: StartWait) => ({ id: "acme-demo-33", ...(waits === undefined ? {} : { waits }) });

// Ruling R43: a HELD cell's reason is the engine's hold (`itemViews[id].waits`), in board 0.1's words, never its `next`.
describe("heldReason", () => {
  test("each of the engine's reasons reads its board word", () => {
    expect(heldReason(item("agent"), NONE)).toBe("NO FREE MACHINE");
    expect(heldReason(item("machineDown"), NONE)).toBe("NO FREE MACHINE");
    expect(heldReason(item("usage"), NONE)).toBe("USAGE");
    expect(heldReason(item("paused"), NONE)).toBe("PAUSED");
    expect(heldReason(item("setup"), NONE)).toBe("SETUP");
  });

  // Issue #35: a batch has no agents at once of its own, so no start waits on one: BATCH FULL went.
  test("no reason reads BATCH FULL", () => {
    const waits: StartWait[] = ["agent", "machineDown", "unticked", "otherAccount", "cloning", "cloneFailed", "usage", "paused", "setup"];
    expect(waits.map(heldWord)).not.toContain("BATCH FULL");
  });

  test("an Item the engine holds for nothing, and a parked one, read null", () => {
    expect(heldReason(item(), NONE)).toBeNull();
    expect(heldReason(item("usage"), new Set(["acme-demo-33"]))).toBeNull();
  });

  test("an Item held by its machine's tick or by two GitHub accounts has its own word (P5-C6, P5-C7)", () => {
    // A free machine lifts neither: they are no NO FREE MACHINE.
    expect(heldWord("unticked")).toBe("AGENTS OFF");
    expect(heldWord("otherAccount")).toBe("TWO ACCOUNTS");
  });

  test("an Item whose open work is another person's waits on them: OTHER PERSON (issue #30)", () => {
    expect(heldWord("person")).toBe("OTHER PERSON");
  });

  test("an Item held for its clone says CLONING; a Tie with no machine up is NO FREE MACHINE (final review I2)", () => {
    expect(heldWord("cloning")).toBe("CLONING");
    expect(heldReason(item("cloning"), NONE)).toBe("CLONING");
  });

  test("an Item whose clone failed says CLONE FAILED (P5-R39)", () => {
    expect(heldWord("cloneFailed")).toBe("CLONE FAILED");
  });

  // Bounded resources (board 0.1, approved 4 Dec): a machine whose room is under a floor holds new work.
  test("disk and memory read the board's words", () => {
    expect(heldWord("disk")).toBe("DISK FULL");
    expect(heldWord("memory")).toBe("LOW MEMORY");
    expect(heldReason(item("disk"), NONE)).toBe("DISK FULL");
    expect(heldReason(item("memory"), NONE)).toBe("LOW MEMORY");
  });

  // Bounded resources (board 0.1, approved 4 Dec): every build or model place of the machine is in use.
  test("a build place and a model place read the board's words, and hold a running Item's new work", () => {
    expect(heldWord("buildPlace")).toBe("BUILD PLACE");
    expect(heldWord("callPlace")).toBe("MODEL PLACE");
    expect(heldReason(item("buildPlace"), NONE)).toBe("BUILD PLACE");
    expect(heldReason(item("callPlace"), NONE)).toBe("MODEL PLACE");
    expect(["DISK FULL", "LOW MEMORY", "BUILD PLACE", "MODEL PLACE"].every((word) => isMachineHold(word as never))).toBe(true);
    expect(isMachineHold("NO FREE MACHINE")).toBe(false);
    expect(isMachineHold(null)).toBe(false);
  });

  test("the word of a line of What holds work now is the same word", () => {
    expect(heldWord("machineDown")).toBe("NO FREE MACHINE");
  });
});

describe("waitsOf", () => {
  test("an Item's view carries its hold; an Item with no view or no hold has none", () => {
    expect(waitsOf({ "acme-demo-33": { waits: "agent" } }, "acme-demo-33")).toEqual({ waits: "agent" });
    expect(waitsOf({ "acme-demo-33": {} }, "acme-demo-33")).toEqual({});
    expect(waitsOf(undefined, "acme-demo-33")).toEqual({});
  });
});
