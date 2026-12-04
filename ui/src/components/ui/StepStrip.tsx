import { useEffect, useRef, useState, type ComponentProps, type ReactNode } from "react";
import type { Mark } from "../../protocol/generated/Mark";
import { recipe } from "./recipe";
import { FOCUS_RING } from "./focusRing";
import { useTooltip } from "./Tooltip";
import { markWord, type LegendKey } from "../../model/strip";

/*
 * The step strip (board 5.14, D7): an Item's flow as one numbered mark per step, a legend, and a box for the current
 * step. A mark is never its colour alone: it has a shape of its own (a small solid dot done, an orbit current, a struck
 * ring skipped, a crossed ring failed), its number, its name read as `step <n> <name> <state>`, and its step's name and
 * state on a hover or a keyboard focus (a tip) and on a press (option P2-C A: "hover or tap a mark: its name"): a press, or
 * Enter or Space on a focused mark, pins the name in a line under the marks until another press, a press elsewhere or
 * Escape. A tap has no hover and the tip never opens on one, so the line is a phone's only home of a name. The orbit is the one
 * motion; reduced motion stops it and the ring stays.
 */

const strip = recipe({ base: "flex min-w-0 flex-col gap-2", variants: {}, defaults: {} });

/** A mark's number: in the mark's colour; done, current, yours and failed speak, skipped and next stay muted. */
const numberLook = recipe({
  base: "font-mono text-xs leading-none",
  variants: {
    mark: {
      done: "text-success",
      current: "text-state-working",
      yours: "text-attention",
      skipped: "text-fg-muted",
      next: "text-fg-muted",
      asks: "text-attention",
      own: "text-state-plan",
      failed: "text-danger",
    },
  },
  defaults: { mark: "next" },
});

/** A mark's ring: its stroke and its fill. */
const ringLook = recipe({
  base: "",
  variants: {
    mark: {
      done: "",
      current: "fill-surface-cell stroke-state-working",
      yours: "fill-attention-tint stroke-attention",
      skipped: "fill-none stroke-fg-muted",
      next: "fill-none stroke-inactive",
      asks: "fill-none stroke-attention",
      own: "fill-none stroke-state-plan",
      failed: "fill-danger-tint stroke-danger",
    },
  },
  defaults: { mark: "next" },
});

/**
 * How a mark looks: its mark, but an own step that waits (`next`) wears violet, the owner's colour (Ruling R45); every
 * other mark of an own step keeps its state's colour. `asks` is gold and still (Ruling R46).
 */
type Look = Mark | "own";

const lookOf = (mark: Mark, own: boolean): Look => (own && mark === "next" ? "own" : mark);

/** A mark's glyph on a 22 by 22 board: one `data-shape` per part. */
function Glyph({ mark, look }: { mark: Mark; look: Look }) {
  if (mark === "done") {
    return <circle data-shape="dot" cx="11" cy="11" r="5" strokeWidth="1.4" className="fill-success stroke-success" />;
  }
  return (
    <>
      <circle data-shape="ring" cx="11" cy="11" r="8" strokeWidth="1.4" className={ringLook({ mark: look })} />
      {mark === "current" ? (
        <circle
          data-shape="orbit"
          cx="11"
          cy="11"
          r="9"
          pathLength="300"
          fill="none"
          strokeWidth="2.4"
          strokeLinecap="round"
          className="animate-state-orbit stroke-state-orbit [stroke-dasharray:38_262] motion-reduce:animate-none"
        />
      ) : null}
      {mark === "skipped" ? <line data-shape="strike" x1="3" y1="11" x2="19" y2="11" strokeWidth="1.4" className="stroke-fg-muted" /> : null}
      {mark === "failed" ? <path data-shape="cross" d="M8 8l6 6M14 8l-6 6" fill="none" strokeWidth="1.6" strokeLinecap="round" className="stroke-danger" /> : null}
    </>
  );
}

/** One mark of the strip, as `Marks` takes it. */
export type StepMarkProps = {
  /** The step's key (`implement`, an own step's `o1`): what a press pins. */
  step: string;
  /** `1` … `15`, `4b`, `R1`, `7a`. */
  number: string;
  /** The step's name: shown on a hover or a focus. */
  name: string;
  mark: Mark;
  /** Whether it is one of the user's own steps: violet while it waits (Ruling R45). */
  own?: boolean;
  /** The mark's accessible name, ending in its state word: "step 7 Implement, tests first current". */
  label: string;
};

/**
 * One mark: a button (a press pins its name; `aria-pressed` says whether it is pinned), named for assistive technology,
 * with its tip beside it. On a phone it is a touch target of 44 by 44 px at least (spec 5.5, `StepMarks` lays out the row).
 */
function StepMark({ number, name, mark, own = false, label, pinned, onPin }: Omit<StepMarkProps, "step"> & { pinned: boolean; onPin(): void }) {
  const { trigger, tooltip } = useTooltip<HTMLButtonElement>(`${name} · ${markWord(mark)}`, { "aria-label": label });
  const look = lookOf(mark, own);
  return (
    <li className="flex min-w-0 justify-center">
      <button
        type="button"
        aria-label={label}
        aria-pressed={pinned}
        data-mark={mark}
        data-pinned={pinned ? "" : undefined}
        {...trigger}
        onClick={onPin}
        className={`flex w-full cursor-pointer flex-col items-center gap-1 border-0 bg-transparent py-2 data-pinned:bg-accent-tint max-wide:min-h-11 ${FOCUS_RING}`}
      >
        <svg viewBox="0 0 22 22" aria-hidden="true" className="w-full max-w-5.5 overflow-visible">
          <Glyph mark={mark} look={look} />
        </svg>
        <span data-part="number" className={numberLook({ mark: look })}>
          {number}
        </span>
      </button>
      {tooltip}
    </li>
  );
}

export type StepMarksProps = { marks: readonly StepMarkProps[] };

/**
 * The marks, one per step, in the flow's order: one row at the wide breakpoint, as many equal columns as the flow has
 * steps (board 5.14's sixteen, Research's seven, a flow's own steps more), and below it as many
 * columns of 44px at least as fit, eight on a phone (two rows, 4b one of them), each mark a touch target of 44px (the row
 * takes the panel's 12px side padding, `-mx-3`, so eight fit 390px). A press pins one's name and state under the row; it goes
 * on a second press on that mark, a press anywhere else, Escape, or the focus leaving the marks.
 */
function StepMarks({ marks }: StepMarksProps) {
  const [pinned, setPinned] = useState<string | null>(null);
  const list = useRef<HTMLUListElement>(null);
  useEffect(() => {
    if (pinned === null) {
      return;
    }
    const elsewhere = (event: PointerEvent) => {
      if (!list.current?.contains(event.target as Node)) {
        setPinned(null);
      }
    };
    const escaped = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setPinned(null);
      }
    };
    document.addEventListener("pointerdown", elsewhere, true);
    document.addEventListener("keydown", escaped, true);
    return () => {
      document.removeEventListener("pointerdown", elsewhere, true);
      document.removeEventListener("keydown", escaped, true);
    };
  }, [pinned]);
  const shown = marks.find(({ step }) => step === pinned);
  return (
    <>
      <ul
        ref={list}
        onBlur={(event) => {
          if (!list.current?.contains(event.relatedTarget as Node | null)) {
            setPinned(null);
          }
        }}
        className="m-0 -mx-3 grid list-none grid-cols-[repeat(auto-fill,minmax(44px,1fr))] p-0 wide:mx-0 wide:auto-cols-fr wide:grid-flow-col wide:grid-cols-none wide:gap-0.5"
      >
        {marks.map(({ step, ...each }) => (
          <StepMark key={step} {...each} pinned={step === pinned} onPin={() => setPinned((now) => (now === step ? null : step))} />
        ))}
      </ul>
      {shown ? (
        <p role="status" data-part="step-pinned" className="m-0 font-mono text-xs">
          {shown.number} · {shown.name} · {markWord(shown.mark)}
        </p>
      ) : null}
    </>
  );
}

/** A legend word's sign and colour. */
const LEGEND: Record<LegendKey, { sign: string; ink: string }> = {
  done: { sign: "●", ink: "text-success" },
  current: { sign: "◌", ink: "text-state-working" },
  yours: { sign: "○", ink: "text-attention" },
  skipped: { sign: "—", ink: "text-fg-muted" },
  next: { sign: "○", ink: "text-fg-muted" },
  asks: { sign: "○", ink: "text-attention" },
  own: { sign: "○", ink: "text-state-plan" },
  failed: { sign: "✗", ink: "text-danger" },
};

export type StepLegendProps = { marks: readonly LegendKey[] };

/** The legend: each mark's sign and its word, in its colour. */
function StepLegend({ marks }: StepLegendProps) {
  return (
    <ul className="m-0 flex list-none flex-wrap gap-x-3 gap-y-1 p-0 text-xs">
      {marks.map((mark) => (
        <li key={mark} className={LEGEND[mark].ink}>
          <span aria-hidden="true">{LEGEND[mark].sign}</span> {markWord(mark)}
        </li>
      ))}
    </ul>
  );
}

const box = recipe({
  base: "flex flex-col gap-1 border bg-surface-field p-3",
  variants: { mark: { current: "border-state-working", yours: "border-attention", failed: "border-danger" } },
  defaults: { mark: "current" },
});

const heading = recipe({
  base: "font-mono text-xs tracking-widest uppercase",
  variants: { mark: { current: "text-state-working", yours: "text-attention", failed: "text-danger" } },
  defaults: { mark: "current" },
});

export type StepBoxProps = {
  /** The mark of the current step: the box's edge and heading take its colour. */
  mark: "current" | "yours" | "failed";
  /** "Step 7 · Implement, tests first". */
  heading: string;
  /** "gh-12 · sonnet/high · WSL Ubuntu · 14 min on this step". */
  facts: string;
  /** Whether its session runs within the limit (the default) or above it: a red line says so (issue #107). */
  limit?: "within" | "above";
};

/** The box of the current step (`.draft` with a coloured edge, board 5.14); a session above the limit adds a red line under its facts. */
function StepBox({ mark, heading: title, facts, limit = "within" }: StepBoxProps) {
  return (
    <div data-part="step-box" className={box({ mark })}>
      <span className={heading({ mark })}>{title}</span>
      <span className="font-mono text-xs">{facts}</span>
      {limit === "above" ? (
        <span data-part="above-limit" className="font-mono text-xs text-danger">
          above the limit
        </span>
      ) : null}
    </div>
  );
}

export type StepStripProps = Omit<ComponentProps<"div">, "className" | "style" | "children"> & {
  /** The group's name. */
  label: string;
  children: ReactNode;
};

/** The step strip's group: put `StepStrip.Marks`, `.Legend` and `.Box` in it. */
function StepStripRoot({ label, children, ...div }: StepStripProps) {
  return (
    <div role="group" aria-label={label} {...div} className={strip()}>
      {children}
    </div>
  );
}

export const StepStrip = Object.assign(StepStripRoot, { Marks: StepMarks, Legend: StepLegend, Box: StepBox });
