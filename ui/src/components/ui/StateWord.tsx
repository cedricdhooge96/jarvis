import type { ComponentProps } from "react";
import { recipe } from "./recipe";

/**
 * The header's state word beside the wordmark (WORKING, WAITING, PAUSED, OFFLINE), in the display
 * face; 12px on the phone. `working` is Jarvis at work (WORKING, board 5.1's `.st.cy`: cyan, Jarvis acts),
 * `attention` waits on the user, `held` is work Jarvis holds (PAUSED, D6:
 * slate's family, in the held cell's word colour), `muted` is a HUD that cannot act (offline),
 * `plain` keeps the text colour.
 */
const stateWord = recipe({
  base: "font-display text-sm font-medium tracking-widest max-wide:text-xs",
  variants: {
    tone: {
      plain: "",
      working: "text-state-working",
      attention: "text-attention",
      held: "text-state-held-word",
      muted: "text-fg-muted",
    },
  },
  defaults: { tone: "plain" },
});

export type StateWordProps = Omit<ComponentProps<"span">, "className" | "style"> & { tone: "plain" | "working" | "attention" | "held" | "muted" };

/** The header's state word in its tone. */
export function StateWord({ tone, ...rest }: StateWordProps) {
  return <span {...rest} className={stateWord({ tone })} />;
}
