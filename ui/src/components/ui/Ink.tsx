import type { ComponentProps } from "react";
import type { Tone } from "../../model/types";
import { recipe } from "./recipe";
import { toneVariants } from "./tones";

/** `.ink-<tone>`: words in a tone's colour inside running text (`TONES`). */
const ink = recipe({
  base: "",
  variants: {
    tone: toneVariants("text"),
    // `mono`: a path or a command in the running text (board 3.4's `~/Repositories`, P5-R36).
    face: { body: "", mono: "font-mono" },
  },
  defaults: { tone: "progress", face: "body" },
});

export type InkProps = Omit<ComponentProps<"span">, "className" | "style"> & { tone: Tone; face?: "body" | "mono" };

/** Inked words: a move's subject in its owner's tone, a review cell's "on reviewer-a"; `mono` for a path among them. */
export function Ink({ tone, face = "body", ...span }: InkProps) {
  return <span {...span} className={ink({ tone, face })} />;
}
