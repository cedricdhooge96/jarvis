import type { ComponentProps } from "react";
import { textLine } from "./textLine";

/** A size in KiB with one decimal, rounded up. */
const kib = (bytes: number) => `${Math.ceil((bytes / 1024) * 10) / 10} KiB`;

export type SizeLineProps = Omit<ComponentProps<"p">, "className" | "style" | "children"> & {
  /** The text's size, in UTF-8 bytes (as the engine counts it). */
  bytes: number;
  /** Its limit, in bytes (4 KiB for Your instructions and an own step's text, 64 KiB for a full prompt). */
  limit: number;
};

/**
 * A text's size against its limit (user-flow P4): "1.3 KiB of 64 KiB" muted, and over the limit "Too large: 65.1 KiB of
 * 64 KiB" in the danger tone, so the words say it, not the colour alone. `data-tone` names the tone for a spec.
 */
export function SizeLine({ bytes, limit, ...p }: SizeLineProps) {
  const over = bytes > limit;
  return (
    <p {...p} data-tone={over ? "danger" : "muted"} className={textLine({ tone: over ? "danger" : "muted" })}>
      {`${over ? "Too large: " : ""}${kib(bytes)} of ${kib(limit)}`}
    </p>
  );
}
