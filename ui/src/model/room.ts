/**
 * A machine's room line (bounded resources; boards 3.9 and 3.13, which draw the same line): its free disk and free
 * memory from `HostView.room`, the part under a floor red, and why new work waits there. The floor is the one the
 * engine names (`RoomView.low`, `room::low`) with its value (`floorTenthsGb`): never guessed from the rounded free
 * disk. Pure: no React, no transport.
 */
import type { RoomView } from "../protocol/generated/RoomView";
import { heldWord } from "./held";

/** A machine's room line: free disk and memory, the one under a floor red, and why. */
export type RoomLineView = {
  disk: string;
  /** None with no read at all: `disk` then says "Not read yet". */
  memory: string | null;
  /** The part under its floor, red (memory pressure reds the memory); none above every floor. */
  low: "disk" | "memory" | null;
  /** "Free disk is under the floor (10 GB). New work on build-box waits: DISK FULL. Running work goes on." */
  note: string | null;
};

/** Tenths of a GB as the line says them: "10 GB", "6.4 GB". */
function tenths(value: number): string {
  return `${value % 10 === 0 ? String(value / 10) : (value / 10).toFixed(1)} GB`;
}

/** "(10 GB)" after "the floor", when the engine sent its value. */
function floorWords(floor: number | null): string {
  return floor === null ? "" : ` (${tenths(floor)})`;
}

/** A machine's room line from its `RoomView`: the floor that holds is the engine's. */
export function roomOf(room: RoomView | undefined, machine: string): RoomLineView {
  if (room === undefined) {
    return { disk: "Not read yet", memory: null, low: null, note: null };
  }
  const disk = room.diskFreeGb === null ? "disk not read" : `${room.diskFreeGb} GB free`;
  const memory = room.memoryFreeTenthsGb === null ? "memory not read" : `${tenths(room.memoryFreeTenthsGb)} memory free`;
  const waits = (word: string) => `New work on ${machine} waits: ${word}. Running work goes on.`;
  switch (room.low) {
    case null:
      return { disk, memory, low: null, note: null };
    case "disk":
      return { disk, memory, low: "disk", note: `Free disk is under the floor${floorWords(room.floorTenthsGb)}. ${waits(heldWord("disk"))}` };
    case "memory":
      return { disk, memory, low: "memory", note: `Free memory is under the floor${floorWords(room.floorTenthsGb)}. ${waits(heldWord("memory"))}` };
    case "pressure":
      return { disk, memory, low: "memory", note: `The memory is under high pressure. ${waits(heldWord("memory"))}` };
  }
}
