import type { ComponentProps } from "react";
import type { Tone } from "../../model/types";
import { recipe } from "./recipe";
import { toneVariants } from "./tones";

/**
 * `.owner-chip.m` with `.chip-<tone>`: a hexagon-ended word on its tone's tint (`TONES`): an Item's state in
 * its panel (the PR view's next move is `MonoChip.Owner` since user-flow Task 19). One of three chip shapes: the
 * attachment chip and the start screen's bordered mono chip are their own primitives.
 */
const ownerChip = recipe({
  base: "inline-flex h-[26px] items-center px-4 font-mono text-xs tracking-widest [clip-path:polygon(10px_0,calc(100%_-_10px)_0,100%_50%,calc(100%_-_10px)_100%,10px_100%,0_50%)]",
  variants: {
    tone: toneVariants("chip"),
    // An Item whose Worker is starting: the chip breathes slowly, opacity only; with reduced motion it stands still.
    motion: { still: "", pulse: "animate-state-fade motion-reduce:animate-none" },
  },
  defaults: { tone: "progress", motion: "still" },
});

export type OwnerChipProps = Omit<ComponentProps<"span">, "className" | "style"> & {
  tone: Tone;
  /** `pulse` while the Item's start is in flight (its cell is STARTING, from the engine's `startInFlight`); `still` by default. */
  motion?: "still" | "pulse";
};

/** The hexagon chip: an Item's state word in its panel. */
export function OwnerChip({ tone, motion, ...span }: OwnerChipProps) {
  return <span {...span} className={ownerChip({ tone, motion })} />;
}
