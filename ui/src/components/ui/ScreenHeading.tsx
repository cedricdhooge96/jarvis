import type { ComponentProps } from "react";
import { recipe } from "./recipe";

/** A screen's one heading (board 3.1's `.h1`): the display face, 18px, a little tracked; 16px on a phone. */
const heading = recipe({
  base: "m-0 font-display text-lg font-medium tracking-wide text-fg max-wide:text-base",
  variants: {},
  defaults: {},
});

/** The `h1` of a screen of its own (the first launch's Machines and Repositories). */
export function ScreenHeading(props: Omit<ComponentProps<"h1">, "className" | "style">) {
  return <h1 {...props} className={heading()} />;
}
