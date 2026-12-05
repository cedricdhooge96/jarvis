import {
  createContext,
  use,
  useCallback,
  useId,
  useRef,
  type ComponentProps,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
  type Ref,
  type RefObject,
} from "react";
import { Label } from "./Label";
import { recipe } from "./recipe";
import { FOCUS_RING, FOCUS_RING_INSET } from "./focusRing";
import { PRESSED } from "./pressed";
import { useTooltip } from "./Tooltip";

/**
 * `.stepper`: a 160 by 44 box, the value between two 44px buttons. On the phone the buttons and
 * the value are 44 tall inside the border (touch targets), so the box is 160 by 46. `wide`: 192 wide,
 * for a value in words ("Auto (3)", boards 3.9 and 5.16).
 */
const stepper = recipe({
  base: "grid h-11 grid-cols-[44px_minmax(0,1fr)_44px] border border-edge bg-surface-field max-wide:h-auto",
  variants: { width: { base: "w-40", wide: "w-48" } },
  defaults: { width: "base" },
});

/** `.stepper-button`. */
const button = recipe({
  base: `w-11 max-wide:min-h-11 cursor-pointer border-0 bg-transparent font-mono text-xl/[normal] text-accent hover:not-disabled:bg-accent-tint ${PRESSED.accent} ${FOCUS_RING_INSET} disabled:cursor-not-allowed disabled:text-inactive`,
  variants: {},
  defaults: {},
});

/** `labelLook="row"`: the caption at the line's start, the box at its end, over a rule (board 4.3's limits row). */
const row = recipe({ base: "flex flex-wrap items-center justify-between gap-2 border-t border-edge pt-2.5", variants: {}, defaults: {} });

/** `labelLook="beside"`: the box at the line's start, its caption after it, no rule (boards 3.1, 3.2, 3.9's agents at once). */
const beside = recipe({ base: "flex flex-wrap items-center gap-2", variants: {}, defaults: {} });

/** `.dialog .stepper-value`: the value, ruled off from the buttons, in tabular mono figures. */
const valueLook = recipe({
  base: `h-full min-h-0 w-full rounded-none border-x border-edge bg-surface-field p-0 text-center font-mono text-base leading-[normal] tabular-nums ${FOCUS_RING}`,
  // A staged value waits for Apply: gold.
  variants: { tone: { live: "text-fg", staged: "text-attention" } },
  defaults: { tone: "live" },
});

/** `.start .stepper-value`: a read-out value, centred between the same rules. */
const outputLook = recipe({
  base: "grid place-items-center border-x border-edge font-mono text-base/[inherit] text-fg tabular-nums",
  variants: {},
  defaults: {},
});

type StepperState = {
  kind: StepperKind;
  tone: "live" | "staged";
  value: number;
  /** The value as it shows: its number, or the caller's words for it. */
  shown: string;
  min: number;
  max: number;
  valueId: string;
  captionId: string;
  valueRef: RefObject<HTMLInputElement | null>;
  /** Steps by `delta`; `from` is the pressed button, which hands the focus to the value if it turns disabled. */
  step(delta: 1 | -1, from?: HTMLElement): void;
};

const StepperContext = createContext<StepperState | null>(null);

function useStepper(): StepperState {
  const state = use(StepperContext);
  if (!state) {
    throw new Error("Stepper parts render inside a Stepper");
  }
  return state;
}

/**
 * `field`: the settings dialog's, a form field (`label` and a read-only spin button,
 * `Stepper.Value`). `readout`: the start screen's, a `span.label` caption naming an `<output>`
 * (`Stepper.Output`), which the buttons alone change.
 */
export type StepperKind = "field" | "readout";

export type StepperProps = {
  kind?: StepperKind;
  value: number;
  min: number;
  max: number;
  onChange(value: number): void;
  /** The `.label` caption that names the value. */
  label: ReactNode;
  /**
   * `caption` (default) shows it over the box; `row` beside it, the caption at the line's start and the box at its
   * end, over a rule (board 4.3's "Limits for this batch"); `beside` the box first, its caption after it, no rule
   * (boards 3.1, 3.2, 3.9's agents at once); `hidden` keeps it for a screen reader only, where a
   * row around the Stepper already shows the setting's name (Settings' `SettingRow`).
   */
  labelLook?: "caption" | "row" | "beside" | "hidden";
  /** `live` (default); `staged`: its value waits for Apply, so it shows in gold (Settings). */
  tone?: "live" | "staged";
  /** The value in words, where a number is not what it means (builds at once's Auto, "Auto (3)"); its number by default. */
  words?: (value: number) => string;
  /** `base` (default) is 160 wide; `wide` is 192, for a value in words. */
  width?: "base" | "wide";
  /** `Stepper.Minus`, `Stepper.Value` (`field`) or `Stepper.Output` (`readout`), and `Stepper.Plus`. */
  children: ReactNode;
};

/**
 * A bounded number with a minus and a plus (`.stepper`): the caption (or a hidden label), then the box. A button is
 * disabled at its bound; when the pressed one turns disabled, the focus moves to the value
 *, so it is not lost to the page. The arrow keys step the value.
 */
function StepperRoot({ kind = "field", value: current, min, max, onChange, label, labelLook = "caption", tone = "live", words = String, width = "base", children }: StepperProps) {
  const valueId = useId();
  const captionId = useId();
  const valueRef = useRef<HTMLInputElement>(null);
  const bounded = (next: number) => Math.min(max, Math.max(min, next));

  function step(delta: 1 | -1, from?: HTMLElement) {
    const next = bounded(current + delta);
    onChange(next);
    if (from && from === document.activeElement && bounded(next + delta) === next) {
      valueRef.current?.focus();
    }
  }

  const caption =
    kind === "field" ? (
      <Label as="label" htmlFor={valueId}>
        {label}
      </Label>
    ) : (
      <Label id={captionId}>{label}</Label>
    );
  if (labelLook === "beside") {
    return (
      <StepperContext value={{ kind, tone, value: current, shown: words(current), min, max, valueId, captionId, valueRef, step }}>
        <div className={beside()}>
          <div className={stepper({ width })}>{children}</div>
          {caption}
        </div>
      </StepperContext>
    );
  }
  if (labelLook === "row") {
    return (
      <StepperContext value={{ kind, tone, value: current, shown: words(current), min, max, valueId, captionId, valueRef, step }}>
        <div className={row()}>
          {caption}
          <div className={stepper({ width })}>{children}</div>
        </div>
      </StepperContext>
    );
  }
  return (
    <StepperContext value={{ kind, tone, value: current, shown: words(current), min, max, valueId, captionId, valueRef, step }}>
      {labelLook === "hidden" ? (
        kind === "field" ? (
          <label className="sr-only" htmlFor={valueId}>
            {label}
          </label>
        ) : (
          <span id={captionId} className="sr-only">
            {label}
          </span>
        )
      ) : (
        caption
      )}
      <div className={stepper({ width })}>{children}</div>
    </StepperContext>
  );
}

type StepButtonProps = Omit<ComponentProps<"button">, "className" | "style" | "children" | "type" | "disabled"> & {
  /** The button has a sign only, so it needs a name ("Fewer agents"). */
  "aria-label": string;
};

function StepButton({ delta, onClick, ...rest }: StepButtonProps & { delta: 1 | -1 }) {
  const { value, min, max, step } = useStepper();
  // A sign only: its name shows as a tooltip, as an `IconButton`'s (spec item 11).
  const { trigger, tooltip } = useTooltip<HTMLButtonElement>(rest["aria-label"], rest);
  return (
    <>
      <button
        type="button"
        disabled={delta < 0 ? value <= min : value >= max}
        {...rest}
        {...trigger}
        onClick={(event: MouseEvent<HTMLButtonElement>) => {
          onClick?.(event);
          step(delta, event.currentTarget);
        }}
        className={button()}
      >
        {delta < 0 ? "−" : "+"}
      </button>
      {tooltip}
    </>
  );
}

/** The minus button (`−`). */
function StepperMinus(props: StepButtonProps) {
  return <StepButton delta={-1} {...props} />;
}

/** The plus button (`+`). */
function StepperPlus(props: StepButtonProps) {
  return <StepButton delta={1} {...props} />;
}

const STEP_KEYS: Partial<Record<string, 1 | -1>> = { ArrowUp: 1, ArrowDown: -1 };

/**
 * The value: a read-only spin button (`role="spinbutton"`, `aria-value*`), named by the caption.
 * A form reads it by its `name`. Arrow Up and Down step it.
 */
function StepperValue({
  ref,
  onKeyDown,
  ...rest
}: Omit<
  ComponentProps<"input">,
  "className" | "style" | "value" | "type" | "readOnly" | "role" | "id" | "ref" | "aria-valuemin" | "aria-valuemax" | "aria-valuenow" | "aria-valuetext"
> & {
  ref?: Ref<HTMLInputElement>;
}) {
  const { kind, tone, value, shown, min, max, valueId, valueRef, step } = useStepper();
  if (kind !== "field") {
    throw new Error("Stepper.Value is a field Stepper's value; a readout Stepper shows Stepper.Output");
  }
  // One merged ref per caller ref: React does not detach and re-attach it on every render.
  const attach = useCallback(
    (node: HTMLInputElement | null) => {
      valueRef.current = node;
      if (typeof ref === "function") {
        ref(node);
      } else if (ref) {
        ref.current = node;
      }
    },
    [ref, valueRef],
  );
  // The caller's handler runs first; the arrow keys still step, unless it prevented the default.
  function keyDown(event: KeyboardEvent<HTMLInputElement>) {
    onKeyDown?.(event);
    const delta = STEP_KEYS[event.key];
    if (delta && !event.defaultPrevented) {
      event.preventDefault();
      step(delta);
    }
  }
  return (
    <input
      {...rest}
      ref={attach}
      id={valueId}
      type="text"
      inputMode="numeric"
      role="spinbutton"
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={value}
      aria-valuetext={shown}
      readOnly
      value={shown}
      onKeyDown={keyDown}
      className={valueLook({ tone })}
    />
  );
}

/** A readout Stepper's value: an `<output>` named by the caption, which the buttons change. */
function StepperOutput(props: Omit<ComponentProps<"output">, "className" | "style" | "children" | "aria-labelledby">) {
  const { kind, shown, captionId } = useStepper();
  if (kind !== "readout") {
    throw new Error("Stepper.Output is a readout Stepper's value; a field Stepper shows Stepper.Value");
  }
  return (
    <output {...props} aria-labelledby={captionId} className={outputLook()}>
      {shown}
    </output>
  );
}

export const Stepper = Object.assign(StepperRoot, { Minus: StepperMinus, Value: StepperValue, Output: StepperOutput, Plus: StepperPlus });
