import { describe, expect, test } from "vitest";
import { ARRIVE_MS, createMotion, FLIP_MS, type Timer } from "./motion";

/** A timer the test runs by hand: each callback with the ms it was set for. */
function manualTimer(): { timer: Timer; due: { ms: number; run: () => void }[] } {
  const due: { ms: number; run: () => void }[] = [];
  return { timer: (run, ms) => due.push({ ms, run }), due };
}

describe("a cell's arrival (board 0.1: BLOCKED flashes once, MERGED sweeps its check once)", () => {
  test("a flip to BLOCKED or MERGED arrives for 800 ms; any other flip does not", () => {
    const { timer, due } = manualTimer();
    const motion = createMotion(timer);
    motion.note([
      { kind: "cell-flipped", itemId: "acme-demo-101", word: "BLOCKED" },
      { kind: "cell-flipped", itemId: "acme-demo-102", word: "MERGED" },
      { kind: "cell-flipped", itemId: "acme-demo-103", word: "WORKING" },
    ]);
    expect([...motion.getSnapshot().arriving]).toEqual(["acme-demo-101", "acme-demo-102"]);
    expect([...motion.getSnapshot().flipping]).toEqual(["acme-demo-101", "acme-demo-102", "acme-demo-103"]);
    expect(due.map(({ ms }) => ms)).toEqual([FLIP_MS, ARRIVE_MS]);
    expect(ARRIVE_MS).toBe(800);
    for (const { run } of due) {
      run();
    }
    expect([...motion.getSnapshot().arriving]).toEqual([]);
    expect([...motion.getSnapshot().flipping]).toEqual([]);
  });

  test("no flip, no arrival: the first snapshot and a reload are quiet", () => {
    const motion = createMotion(manualTimer().timer);
    const before = motion.getSnapshot();
    motion.note([]);
    expect(motion.getSnapshot()).toBe(before);
    expect(before.arriving.size).toBe(0);
  });
});
