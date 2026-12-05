import type { ComponentProps } from "react";
import { Label } from "./Label";
import { recipe } from "./recipe";

/**
 * Boards 3.9 and 3.13's room line: "ROOM 120 GB free · 9.1 GB memory free". `inline` sits in a line it shares (a
 * resource machine's head, a card's column beside its steppers); `ruled` is a card's own row under a 1px rule (board
 * 3.9's unticked machine).
 */
const line = recipe({
  base: "flex min-w-0 flex-wrap items-baseline gap-x-2.5",
  variants: { look: { inline: "", ruled: "border-t border-edge pt-1.5" } },
  defaults: { look: "inline" },
});

/** The note under it: why new work waits there (board 0.1's `.ev`). */
const NOTE = "text-xs text-fg-muted max-wide:text-sm/[inherit]";

export type RoomLineProps = {
  /** "120 GB free", "disk not read", "Not read yet". */
  disk: string;
  /** "9.1 GB memory free"; none with no read at all. */
  memory: string | null;
  /** The part under its floor: red. */
  low: "disk" | "memory" | null;
  look?: "inline" | "ruled";
  [data: `data-${string}`]: string | undefined;
};

/** A machine's free disk and free memory, the part under a floor red. */
function RoomLineRoot({ disk, memory, low, look = "inline", ...data }: RoomLineProps) {
  const part = (words: string, which: "disk" | "memory") => (
    <span data-part={`room-${which}`} className={low === which ? "text-danger" : undefined}>
      {words}
    </span>
  );
  return (
    <div data-part="room" {...data} className={line({ look })}>
      <Label>Room</Label>
      <span>
        {part(disk, "disk")}
        {memory === null ? null : (
          <>
            {" · "}
            {part(memory, "memory")}
          </>
        )}
      </span>
    </div>
  );
}

/** Why new work waits on the machine: "Free disk is under the floor (10 GB). New work on build-box waits: DISK FULL. …". */
function RoomLineNote(props: Omit<ComponentProps<"p">, "className" | "style">) {
  return <p data-part="room-note" {...props} className={NOTE} />;
}

/**
 * The room line of a machine (bounded resources), the same on its card (board 3.9, every machine, ticked or not) and
 * on its resource panel (board 3.13): `RoomLine` and, under a floor, `RoomLine.Note` with `roomOf`'s words.
 */
export const RoomLine = Object.assign(RoomLineRoot, { Note: RoomLineNote });
