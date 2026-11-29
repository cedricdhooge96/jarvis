import type { ComponentProps } from "react";
import { recipe } from "./recipe";

/**
 * A one-time code shown here to be typed on another device (the gateway's pairing code): large,
 * mono, letter-spaced and selectable. Its groups (`ABCD 2345`) stay whole; a column narrower than
 * the code (a phone's Settings) wraps it between them, and inside a group only when the group
 * alone is wider: never past the edge. `size="row"` is board 3.3's code on a tool row (a sign-in's
 * device code): 20px in the accent, as Jarvis gives it.
 */
const oneTimeCode = recipe({
  base: "font-mono tracking-widest [overflow-wrap:anywhere] select-text",
  variants: {
    // `pair`: as large as a phone fits a group in (36px), 60px on a desktop.
    size: { pair: "text-4xl text-fg wide:text-6xl", row: "text-xl text-accent" },
  },
  defaults: { size: "pair" },
});

export type OneTimeCodeProps = Omit<ComponentProps<"p">, "className" | "style"> & {
  /** `pair` (default): the pairing screen's; `row`: a tool row's sign-in code (board 3.3). */
  size?: "pair" | "row";
};

export function OneTimeCode({ size = "pair", ...props }: OneTimeCodeProps) {
  return <p {...props} className={oneTimeCode({ size })} />;
}
