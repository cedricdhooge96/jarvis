import type { ReactNode } from "react";
import { recipe } from "./recipe";
import type { Tone } from "../../model/types";
import { toneVariants } from "./tones";

/**
 * `.state-chip` with `.chip-<tone>` (`TONES`): where a message to the agent stands, at the end of its
 * history line. A square chip, unlike `OwnerChip`'s hexagon (Ruling 6a: one primitive a shape).
 */
const stateChip = recipe({
  base: "inline-block px-1.5 text-xs/[inherit]",
  variants: {
    tone: toneVariants("chip"),
  },
  defaults: { tone: "idle" },
});

/** A message's state chip: sending, sent, resumed, new agent, or why it was not sent. */
export function StateChip({ tone, children }: { tone: Tone; children: ReactNode }) {
  return <span className={stateChip({ tone })}>{children}</span>;
}
