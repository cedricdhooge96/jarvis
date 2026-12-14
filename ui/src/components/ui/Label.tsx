import type { ComponentProps, Ref } from "react";
import { recipe } from "./recipe";

/** `.label`: a small mono caption in capitals. */
const label = recipe({
  base: "font-mono text-xs tracking-widest uppercase max-wide:tracking-widest",
  variants: {
    // `.lbl.cy` (board 5.10's "Always allowed in …"): the caption in the accent, for a pane that is a list of what the user granted.
    // `success` (`.lbl.gr`): board 4.3's "Understood", what Jarvis read. `attention` (`.lbl.go`): board R.3's "Needs you (20)".
    tone: { muted: "text-fg-muted", accent: "text-accent", success: "text-success", plain: "text-fg", attention: "text-attention" },
    // `scaled`: one step larger on a phone; `small`: 12px there too, for a head that holds one line (board 7.6's hive head).
    size: { scaled: "max-wide:text-sm/[inherit]", small: "" },
  },
  defaults: { tone: "muted", size: "scaled" },
});

export type LabelProps = Omit<ComponentProps<"label">, "className" | "style" | "ref"> & {
  /** `span` in running text, `p` on its own line, `label` naming a field. */
  as?: "span" | "p" | "label";
  /** `muted` (default), `accent` (cyan), `success` (green), `plain` (the text colour: board 6.3's "Batches") or `attention` (gold: board R.3's "Needs you (20)" over the desk's cards). */
  tone?: "muted" | "accent" | "success" | "plain" | "attention";
  /** `scaled` (default): 14px on a phone; `small`: 12px there too. */
  size?: "scaled" | "small";
  ref?: Ref<HTMLElement>;
};

/** The `.label` caption. */
export function Label({ as = "span", tone = "muted", size = "scaled", ref, ...rest }: LabelProps) {
  // The three tags take the same props; typed as the widest, `label`, so one ref type fits.
  const Tag = as as "label";
  return <Tag ref={ref as Ref<HTMLLabelElement>} {...rest} className={label({ tone, size })} />;
}
