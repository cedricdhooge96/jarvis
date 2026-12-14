import type { ComponentProps, ReactNode } from "react";
import { useId } from "react";
import { chipBox } from "./chipBox";
import { FOCUS_RING_INSET } from "./focusRing";
import { LockIcon } from "./LineIcon";
import { PRESSED } from "./pressed";
import { recipe } from "./recipe";

/*
 * Board 3.6's slim step card: one row of the flow builder's step list, its number, its name and one line (the part
 * that opens the step's panel), then at its end the step's chips and its switch or `Required`. A selected card wears
 * the accent's edge; an own step (`look="own"`) the violet edge of its `Yours` chip. Variants are a closed set.
 */
const card = recipe({
  base: "flex min-w-0 items-center gap-2 border bg-surface-field pr-2",
  variants: {
    look: { "built-in": "", own: "border-l-2 border-l-state-plan" },
    selected: { no: "border-edge", yes: "border-accent bg-accent-tint" },
  },
  defaults: { look: "built-in", selected: "no" },
});

/**
 * The card's pressable part, a 44px touch target: the number in a fixed column, then the name, never cut (it wraps on
 * a short line: parity M2 of P4), and the line, which takes the room left beside the name or wraps under it, never
 * under the number and never under the chips (board 3.6).
 */
const OPEN = `flex min-h-11 min-w-0 flex-1 cursor-pointer items-center gap-3 border-0 bg-transparent px-3 py-1.5 text-left font-body text-sm/[normal] text-fg ${PRESSED.tint} ${FOCUS_RING_INSET}`;

type DivProps<E extends "div" | "li" | "section" | "span" | "p"> = Omit<ComponentProps<E>, "className" | "style">;

export type StepCardProps = DivProps<"li"> & {
  /** `own`: the user's own step (a violet edge at its start). */
  look?: "built-in" | "own";
  /** Its panel shows beside the list (the accent's edge). */
  selected?: boolean;
};

/** One step's card, a list item of `StepCard.Group`. */
function StepCardRoot({ look = "built-in", selected = false, ...li }: StepCardProps) {
  return <li {...li} data-selected={selected ? "true" : undefined} className={card({ look, selected: selected ? "yes" : "no" })} />;
}

export type StepCardOpenProps = Omit<ComponentProps<"button">, "className" | "style" | "type" | "children"> & {
  /** The step's number (`5`, `R1`, `7a`). */
  number: string;
  name: string;
  /** Its one line (board 3.6's middle column); none on the phone's collapsed card. */
  summary?: ReactNode;
  /** What shows between the name and the line: the `Yours` chip of an own step. */
  tag?: ReactNode;
};

/** The pressable part: it opens the step's panel (beside the list, or the phone's sheet). Its name is the step's. */
function StepCardOpen({ number, name, summary, tag, ...button }: StepCardOpenProps) {
  return (
    <button type="button" data-action="open-step" {...button} className={OPEN}>
      <span data-part="step-number" className="w-7 flex-none font-mono text-xs text-fg-muted">
        {number}
      </span>
      {tag}
      <span className="flex min-w-0 flex-1 flex-wrap items-baseline gap-x-3 gap-y-0.5">
        <span data-part="step-name" className="max-w-full min-w-0 font-semibold [overflow-wrap:anywhere]">
          {name}
        </span>
        {summary === undefined ? null : (
          <span data-part="step-summary" className="min-w-0 flex-1 basis-48 text-fg-muted">
            {summary}
          </span>
        )}
      </span>
    </button>
  );
}

/** The chips and the control at the card's end, on one line. */
function StepCardAside(props: DivProps<"div">) {
  return <div {...props} className="flex flex-none items-center gap-2" />;
}

/** `Required` in place of the switch (board 3.6): the lock and the word, muted capitals. */
function StepCardRequired() {
  return (
    <span data-part="required" className="inline-flex min-h-11 items-center gap-1 px-2 font-mono text-xs tracking-wider text-fg-muted uppercase">
      <LockIcon />
      Required
    </span>
  );
}

export type StepCardDecidesProps = Omit<ComponentProps<"button">, "className" | "style" | "type" | "children" | "onClick"> & {
  decides: "automatic" | "askMe";
  /** Turns Automatic into Ask me and back; none for a step whose "who decides" is fixed (a plain chip). */
  onToggle?: () => void;
  /** `staged`: its value waits for Apply (gold edge and words). */
  tone?: "live" | "staged";
};

/**
 * The decides chip (board 3.6, board 0.1: colour says who acts): `Auto` neutral for Automatic, `You` gold for Ask me.
 * With `onToggle` it is a button that changes in place (the phone's collapsed card); else a plain chip.
 */
function StepCardDecides({ decides, onToggle, tone = "live", ...button }: StepCardDecidesProps) {
  const look = tone === "staged" ? "decides-staged" : decides === "askMe" ? "decides-you" : "decides-auto";
  const words = decides === "askMe" ? "You" : "Auto";
  if (onToggle === undefined) {
    return (
      <span data-part="decides" data-decides={decides} className={chipBox({ look, size: "inline" })}>
        {words}
      </span>
    );
  }
  return (
    <button type="button" data-part="decides" data-decides={decides} {...button} onClick={onToggle} className={chipBox({ look, size: "control" })}>
      {words}
    </button>
  );
}

/** A dashed `+ YOUR STEP` row at one of D13's points (board 3.6): where an own step goes in a code flow. */
function StepCardSlot({ children, ...li }: DivProps<"li"> & { children: ReactNode }) {
  return (
    <li data-part="your-step" {...li} className="flex min-h-8 items-center border border-dashed border-edge px-3 font-mono text-xs tracking-wider text-fg-muted uppercase">
      {children}
    </li>
  );
}

export type StepCardAddSlotProps = Omit<ComponentProps<"button">, "className" | "style" | "type"> & {
  /** The point's words, on the row (`data-point`). */
  "data-point"?: string;
};

/**
 * A dashed `+ YOUR STEP` row that opens the own-step editor at its point (user-flow P4 Task 14): the row is one button,
 * a 44px touch target below the wide breakpoint, its name the caller's ("+ Your step after implement").
 */
function StepCardAddSlot({ "data-point": point, ...button }: StepCardAddSlotProps) {
  return (
    <li data-part="your-step" data-point={point} className="flex border border-dashed border-edge">
      <button
        type="button"
        data-action="add-own-step"
        {...button}
        className={`flex min-h-8 flex-1 cursor-pointer items-center border-0 bg-transparent px-3 text-left font-mono text-xs tracking-wider text-fg-muted uppercase hover:text-fg max-wide:min-h-11 ${PRESSED.tint} ${FOCUS_RING_INSET}`}
      />
    </li>
  );
}

export type StepCardGroupProps = DivProps<"div"> & {
  /** The group's caption: Intake, Plan, Build, Ship, Finish (board 3.6). */
  label: string;
  /** When the group's steps run, after the caption (board R.9: "Runs only on a take-over"); none where the caption says it. */
  note?: string;
  children: ReactNode;
};

/** A group of the step list: its caption (and its note) over its cards, a named list. */
function StepCardGroup({ label, note, children, ...section }: StepCardGroupProps) {
  const id = useId();
  const caption = (
    <h4 id={id} data-part="group-label" className="font-mono text-xs tracking-widest text-accent uppercase">
      {label}
    </h4>
  );
  return (
    <div role="group" data-part="step-group" aria-labelledby={id} {...section} className="flex min-w-0 flex-col gap-1">
      {note === undefined ? (
        caption
      ) : (
        <div className="flex flex-wrap items-baseline gap-x-3">
          {caption}
          <span data-part="group-note" className="text-sm text-fg-muted">
            {note}
          </span>
        </div>
      )}
      <ul className="flex min-w-0 flex-col gap-1">{children}</ul>
    </div>
  );
}

export const StepCard = Object.assign(StepCardRoot, {
  Open: StepCardOpen,
  Aside: StepCardAside,
  Required: StepCardRequired,
  Decides: StepCardDecides,
  Slot: StepCardSlot,
  AddSlot: StepCardAddSlot,
  Group: StepCardGroup,
});
