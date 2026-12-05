import { describe, expect, test } from "vitest";
import { roomOf } from "./room";

describe("roomOf", () => {
  test("a room above the floors has no note", () => {
    expect(roomOf({ diskFreeGb: 120, memoryFreeTenthsGb: 91, low: null, floorTenthsGb: null }, "m")).toEqual({ disk: "120 GB free", memory: "9.1 GB memory free", low: null, note: null });
  });

  // Fix round 1 (I1, Ruling R18): the floor is the engine's, never guessed from the rounded free disk.
  test("a disk that rounds to its floor is still under it, with the floor's own value", () => {
    expect(roomOf({ diskFreeGb: 10, memoryFreeTenthsGb: 80, low: "disk", floorTenthsGb: 100 }, "big-box")).toEqual({
      disk: "10 GB free",
      memory: "8 GB memory free",
      low: "disk",
      note: "Free disk is under the floor (10 GB). New work on big-box waits: DISK FULL. Running work goes on.",
    });
  });

  test("a small disk's floor is 5 % of it: the note says 6.4 GB", () => {
    expect(roomOf({ diskFreeGb: 6, memoryFreeTenthsGb: 80, low: "disk", floorTenthsGb: 64 }, "laptop").note).toBe(
      "Free disk is under the floor (6.4 GB). New work on laptop waits: DISK FULL. Running work goes on.",
    );
  });

  test("a disk under 10 GB above its floor leaves the memory's floor: LOW MEMORY, never DISK FULL", () => {
    expect(roomOf({ diskFreeGb: 8, memoryFreeTenthsGb: 15, low: "memory", floorTenthsGb: 20 }, "laptop")).toEqual({
      disk: "8 GB free",
      memory: "1.5 GB memory free",
      low: "memory",
      note: "Free memory is under the floor (2 GB). New work on laptop waits: LOW MEMORY. Running work goes on.",
    });
  });

  test("memory pressure with more than 2 GB free reds the memory and says the pressure", () => {
    expect(roomOf({ diskFreeGb: 50, memoryFreeTenthsGb: 30, low: "pressure", floorTenthsGb: null }, "m")).toEqual({
      disk: "50 GB free",
      memory: "3 GB memory free",
      low: "memory",
      note: "The memory is under high pressure. New work on m waits: LOW MEMORY. Running work goes on.",
    });
  });

  test("what a read left out is not read; no read at all is not read yet", () => {
    expect(roomOf({ diskFreeGb: null, memoryFreeTenthsGb: null, low: null, floorTenthsGb: null }, "m")).toMatchObject({ disk: "disk not read", memory: "memory not read" });
    expect(roomOf(undefined, "m")).toEqual({ disk: "Not read yet", memory: null, low: null, note: null });
  });
});
