import { useId, type ComponentProps } from "react";
import { chipBox } from "./chipBox";
import { recipe } from "./recipe";

/** What one step does for an Item, as the wire's `Verdict` says (`flow::verdicts`). */
export type VerdictKind = "runs" | "asksYou" | "skipped" | "dependsOn";

/**
 * Each verdict's words and chip (board 3.7; board 0.1: colour says who acts): `Will run` cyan (Jarvis acts), `Will ask
 * you` gold (the user acts), `Skipped` neutral, and `Depends` (D22: a fact not read yet, the rating or the change; the
 * board draws none) neutral on a dashed edge, as a step that may yet run.
 */
const VERDICTS = {
  runs: { words: "Will run", look: "verdict-runs" },
  asksYou: { words: "Will ask you", look: "verdict-asks" },
  skipped: { words: "Skipped", look: "verdict-skipped" },
  dependsOn: { words: "Depends", look: "verdict-depends" },
} as const;

const name = recipe({
  base: "min-w-0 [overflow-wrap:anywhere]",
  variants: { own: { no: "text-fg", yes: "text-state-plan" } },
  defaults: { own: "no" },
});

/** The chip: its verdict's look at one width, its words centred on one line (board 3.7's chip column; "Will ask you" in our 12px capitals takes 112px). */
const chip = (verdict: VerdictKind) => `${chipBox({ look: VERDICTS[verdict].look, size: "inline" })} w-28 justify-center whitespace-nowrap`;

/**
 * A row: the number (a fixed column), the name, the chip at one width and the reason. At the wide breakpoint the four sit
 * on one line; below it the reason goes under the name. Nothing is cut short (no touch path would show the rest): a
 * long name or reason wraps.
 */
const ROW =
  "grid grid-cols-[1.75rem_minmax(0,1fr)_7rem] items-center gap-x-2 gap-y-0.5 border-t border-edge py-1 text-sm wide:grid-cols-[1.75rem_minmax(0,11rem)_7rem_minmax(0,1fr)] max-wide:py-1.5";

export type VerdictRowsProps = Omit<ComponentProps<"ul">, "className" | "style"> & {
  /** The list's name: "Preview of Feature on #102". */
  label: string;
};

/** Board 3.7's step rows (user-flow P4 Task 15): a list named by `label`, one `VerdictRows.Row` per step. */
function VerdictRowsRoot({ label, children, ...ul }: VerdictRowsProps) {
  return (
    <ul aria-label={label} {...ul} className="m-0 flex list-none flex-col p-0">
      {children}
    </ul>
  );
}

export type VerdictRowProps = Omit<ComponentProps<"li">, "className" | "style" | "children"> & {
  /** The step's number (`5`, `7a`, `R1`). */
  number: string;
  name: string;
  /** An own step: "Yours · <its name>" in violet (board 3.7). */
  own?: boolean;
  verdict: VerdictKind;
  /** Why, or what the user does (`you start it`, `no dev server`); none for a step that runs. */
  why: string;
};

/** One step's row. */
function VerdictRow({ number, name: words, own = false, verdict, why, ...li }: VerdictRowProps) {
  const id = useId();
  const shown = VERDICTS[verdict];
  return (
    <li {...li} data-verdict={verdict} data-own={own ? "true" : undefined} aria-describedby={why === "" ? undefined : id} className={ROW}>
      <span data-part="number" className="font-mono text-xs text-fg-muted">
        {number}
      </span>
      <span data-part="name" className={name({ own: own ? "yes" : "no" })}>
        {own ? `Yours · ${words}` : words}
      </span>
      <span data-part="verdict" className={chip(verdict)}>
        {shown.words}
      </span>
      {why === "" ? null : (
        <span id={id} data-part="why" className="col-start-2 col-end-4 min-w-0 text-xs text-fg-muted [overflow-wrap:anywhere] wide:col-start-auto wide:col-end-auto">
          {why}
        </span>
      )}
    </li>
  );
}

export const VerdictRows = Object.assign(VerdictRowsRoot, { Row: VerdictRow });
