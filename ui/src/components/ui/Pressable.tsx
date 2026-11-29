import type { ComponentProps, CSSProperties } from "react";
import type { CustomProperties } from "../../model/geometry";
import { recipe } from "./recipe";

/**
 * The hit area of a hex cell: `hx` is its scoped CSS (`index.css`), whose ring and outline the cell's frame draws
 * (`HexCell`); it sets no word colour: the cell's state gives its ink. The option row is `OptionRow` (Ruling 8c); the
 * start screen's scope card went with the start screen, and New batch's source cards are `ChoiceCards` (P3 Task 14).
 */
const pressable = recipe({ base: "", variants: { variant: { hex: "hx" } }, defaults: { variant: "hex" } });

export type PressableProps = Omit<ComponentProps<"button">, "className" | "style" | "type"> & {
  /** A hex cell, in its cell's state. */
  variant: "hex";
  /** The current pick: its `aria-pressed`. */
  selected?: boolean;
  /** Placement by custom properties only (`--x`, `--y`). */
  style?: CustomProperties;
};

/**
 * A large hit area that is not a plain button: a hex cell. It is always `type="button"`, and a toggle, so its
 * selection is `aria-pressed`.
 */
export function Pressable({ variant, selected, style, ...button }: PressableProps) {
  return <button type="button" aria-pressed={selected} {...button} className={pressable({ variant })} style={style as CSSProperties | undefined} />;
}
