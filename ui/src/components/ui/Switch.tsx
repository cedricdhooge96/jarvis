import type { ComponentProps, ReactNode } from "react";
import { recipe } from "./recipe";
import { FOCUS_RING } from "./focusRing";
import { PRESSED } from "./pressed";

/**
 * `.switch`: a bordered 44px row that is one toggle, the track, then
 * its mono label and its muted detail. On the phone it takes the whole row (`fill`), or only its words' width beside
 * the control it turns on (`fit`: a usage rule's threshold, D17 U6 A). Disabled, it greys its label and track (its knob
 * still on the side of its value) and ignores a click.
 */
const switchRow = recipe({
  base: `inline-flex min-h-11 cursor-pointer items-center gap-2.5 rounded-none border border-edge bg-transparent px-3 font-body text-sm/[normal] text-fg ${PRESSED.tint} ${FOCUS_RING} disabled:cursor-not-allowed`,
  variants: { width: { fill: "max-wide:w-full", fit: "" } },
  defaults: { width: "fill" },
});

/** `.switch-track` and its knob (`::after`): off on the left in slate, on to the right in cyan. */
const track = recipe({
  base: "relative h-[18px] w-[34px] flex-none border after:absolute after:top-0.5 after:h-3 after:w-3 after:content-['']",
  variants: {
    state: {
      off: "border-accent-dim after:left-0.5 after:bg-inactive",
      on: "border-accent bg-accent-tint after:left-[18px] after:bg-accent",
      // On while staged, not applied yet: gold.
      "staged-on": "border-attention bg-attention-tint after:left-[18px] after:bg-attention",
      "staged-off": "border-attention after:left-0.5 after:bg-attention",
      disabled: "border-edge after:left-0.5 after:bg-inactive",
      // Disabled and on: greyed, its knob still to the right, so the switch never reads off while on.
      "disabled-on": "border-edge after:left-[18px] after:bg-inactive",
    },
  },
  defaults: { state: "off" },
});

/** The bare switch's 44px hit box around its track: no edge at rest, the pressed tint and edge while held. */
const bare = recipe({
  base: `inline-flex min-h-11 min-w-11 cursor-pointer items-center justify-center rounded-none border border-transparent bg-transparent p-0 ${PRESSED.tint} ${FOCUS_RING} disabled:cursor-not-allowed`,
  variants: {},
  defaults: {},
});

const label = recipe({
  base: "font-mono tracking-wider uppercase",
  variants: { state: { live: "", staged: "text-attention", disabled: "text-fg-muted" } },
  defaults: { state: "live" },
});

export type SwitchProps = Omit<ComponentProps<"button">, "className" | "style" | "type" | "role" | "children" | "onClick"> & {
  checked: boolean;
  /** `live` (default); `staged`: its value waits for Apply, so it wears gold (Settings). */
  tone?: "live" | "staged";
  /** Its name, in capitals ("Copilot"). */
  label: ReactNode;
  /** What it turns on or off, after the name ("Slack DM Mon-Fri 08-17"); none when the name says it. */
  detail?: ReactNode;
  /** On the phone: the whole row (`fill`, default), or its words' width beside the field it turns on (`fit`). */
  width?: "fill" | "fit";
  onCheckedChange(checked: boolean): void;
};

/** A toggle that reads on or off (`role="switch"`, `aria-checked`), named by its label and detail. */
function SwitchRoot({ checked, tone = "live", label: name, detail, width = "fill", onCheckedChange, disabled, ...button }: SwitchProps) {
  const staged = tone === "staged" && !disabled;
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      disabled={disabled}
      {...button}
      data-tone={tone}
      onClick={() => onCheckedChange(!checked)}
      className={switchRow({ width })}
    >
      <span aria-hidden="true" className={track({ state: disabled ? (checked ? "disabled-on" : "disabled") : staged ? (checked ? "staged-on" : "staged-off") : checked ? "on" : "off" })} />
      <span className={label({ state: disabled ? "disabled" : staged ? "staged" : "live" })}>{name}</span>
      {detail ? <span className="text-fg-muted">{detail}</span> : null}
    </button>
  );
}

export type SwitchBareProps = Omit<ComponentProps<"button">, "className" | "style" | "type" | "role" | "children" | "onClick" | "aria-label"> & {
  checked: boolean;
  /** Its name, as no words show: "Leave out #102". */
  "aria-label": string;
  onCheckedChange(checked: boolean): void;
};

/**
 * The track alone, no box and no words (board 4.4's Out column: a column caption names the switches): a 44px touch
 * target around the 34px track, which reads on or off as `Switch`'s does.
 */
function SwitchBare({ checked, onCheckedChange, disabled, ...button }: SwitchBareProps) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      disabled={disabled}
      {...button}
      onClick={() => onCheckedChange(!checked)}
      className={bare()}
    >
      <span aria-hidden="true" className={track({ state: disabled ? (checked ? "disabled-on" : "disabled") : checked ? "on" : "off" })} />
    </button>
  );
}

export const Switch = Object.assign(SwitchRoot, { Bare: SwitchBare });
