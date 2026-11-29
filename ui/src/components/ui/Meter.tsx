import type { ComponentProps } from "react";
import type { CustomProperties } from "../../model/geometry";
import { recipe } from "./recipe";

/**
 * A meter's bar: a track in the panel's edge colour with a fill to the percent. The fill's width is the custom property
 * `--meter`, the one value a caller cannot write as a class. `inline` (board 5.13's usage card): the label, a 6px bar
 * and the number on one line, a gold fill (the card asks the user). `stacked` (board 5.16's Limits and usage): the label
 * and the number on one line over an 8px bar, the full width, an accent fill (a fact to read).
 */
const root = recipe({
  base: "font-mono text-xs",
  variants: { look: { inline: "flex items-center gap-2.5", stacked: "grid grid-cols-[1fr_auto] items-center gap-x-2 gap-y-1" } },
  defaults: { look: "inline" },
});

const track = recipe({
  base: "bg-edge",
  variants: { look: { inline: "h-1.5 grow", stacked: "order-last col-span-2 h-2" } },
  defaults: { look: "inline" },
});

const fill = recipe({
  base: "h-full w-(--meter)",
  variants: { look: { inline: "bg-attention", stacked: "bg-accent" } },
  defaults: { look: "inline" },
});

export type MeterProps = Omit<ComponentProps<"div">, "className" | "style" | "children" | "role"> & {
  /** `inline` (default; board 5.13) or `stacked` (board 5.16). */
  look?: "inline" | "stacked";
  /** What the bar measures, in words: "7 days". */
  label: string;
  /** How much of it is used, 0 to 100: kept on the bar, and rounded for its words; null while it cannot be read ("unknown"). */
  percent: number | null;
};

/** What a meter says of a value it cannot read (board 5.16 FAILS). */
const UNKNOWN = "unknown";

/**
 * `role="meter"`: a label, a bar filled to a percent, and the number ("7 days  [=====   ]  85 %", board 5.13). The
 * number is the bar's words, so the bar is never its colour alone. With no percent the bar is empty and the words say
 * "unknown", with no value.
 */
export function Meter({ look = "inline", label, percent, ...rest }: MeterProps) {
  const used = percent === null ? null : Math.min(100, Math.max(0, percent));
  const words = used === null ? UNKNOWN : `${Math.round(used)} %`;
  const style: CustomProperties = { "--meter": `${used ?? 0}%` };
  return (
    <div
      {...rest}
      role="meter"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      {...(used === null ? {} : { "aria-valuenow": used })}
      aria-valuetext={words}
      className={root({ look })}
    >
      <span className="text-fg-muted">{label}</span>
      <div data-part="track" className={track({ look })}>
        <div className={fill({ look })} style={style} />
      </div>
      <span className="text-fg">{words}</span>
    </div>
  );
}
