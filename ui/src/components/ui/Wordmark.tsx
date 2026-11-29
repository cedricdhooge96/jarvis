import { recipe } from "./recipe";

/** `.wordmark`: the name in the display face, in every view's header. */
const wordmark = recipe({
  base: "font-display text-xl font-bold tracking-widest text-accent max-wide:text-sm",
  variants: {},
  defaults: {},
});

/** JARVIS, as the header shows it. */
export function Wordmark() {
  return <span className={wordmark()}>JARVIS</span>;
}
