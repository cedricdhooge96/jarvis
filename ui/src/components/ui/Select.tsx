import { useId, type ComponentProps } from "react";
import { FOCUS_RING } from "./focusRing";
import { Label } from "./Label";
import { recipe } from "./recipe";

/**
 * The boards' `.field.val` with its cyan `▾` (board 4.1's Repository): a native `select` in the field's frame, the
 * browser's own arrow hidden and the `▾` drawn at its end. 44px tall; 16px on a phone, so a phone does not zoom in.
 */
const select = recipe({
  base: `min-h-11 w-full min-w-0 cursor-pointer appearance-none rounded-none border border-edge bg-surface-field py-2 pr-9 pl-3 font-body text-sm/[normal] text-fg disabled:cursor-not-allowed disabled:text-fg-muted max-wide:text-base ${FOCUS_RING}`,
  variants: {},
  defaults: {},
});

/** The field's own width beside other parts in a row: the row's (`fill`, default), or at least 12rem or 8rem. */
const box = recipe({
  base: "flex min-w-0 flex-col gap-1",
  variants: { width: { fill: "", wide: "min-w-48", short: "min-w-32" } },
  defaults: { width: "fill" },
});

export type SelectOption<V extends string> = { value: V; label: string };

export type SelectProps<V extends string> = Omit<ComponentProps<"select">, "className" | "style" | "value" | "onChange" | "children" | "multiple"> & {
  /** What the value is, which names the field. */
  label: string;
  /** `caption` (default) shows the label over the field; `hidden` keeps it for assistive technology only. */
  labelLook?: "caption" | "hidden";
  value: V;
  /** The values to choose from, in their order. */
  options: readonly SelectOption<V>[];
  onValueChange(value: V): void;
  /** `fill` (default): the row's width; `wide` or `short`: at least 12rem or 8rem beside other parts of a wrapping row. */
  width?: "fill" | "wide" | "short";
};

/** A labelled drop-down of a few values: one value out of a list that may be long (a repository out of the connected ones). */
export function Select<V extends string>({ label, labelLook = "caption", value, options, onValueChange, id, width = "fill", ...rest }: SelectProps<V>) {
  const ownId = useId();
  const selectId = id ?? ownId;
  return (
    <div className={box({ width })}>
      {labelLook === "caption" ? (
        <Label as="label" htmlFor={selectId}>
          {label}
        </Label>
      ) : null}
      <div className="relative flex min-w-0">
        <select
          {...rest}
          id={selectId}
          aria-label={labelLook === "hidden" ? label : undefined}
          value={value}
          className={select()}
          onChange={(event) => {
            const picked = options.find((each) => each.value === event.target.value);
            if (picked) {
              onValueChange(picked.value);
            }
          }}
        >
          {options.map((each) => (
            <option key={each.value} value={each.value}>
              {each.label}
            </option>
          ))}
        </select>
        <span aria-hidden="true" className="pointer-events-none absolute top-1/2 right-3 -translate-y-1/2 text-accent">
          ▾
        </span>
      </div>
    </div>
  );
}
