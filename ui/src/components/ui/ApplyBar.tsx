import { Fragment, useId, type ComponentProps } from "react";
import type { Change } from "../../model/settings/draft";
import { FOCUS_RING } from "./focusRing";
import { IconButton } from "./IconButton";
import { LineIcon } from "./LineIcon";
import { PRESSED } from "./pressed";
import { recipe } from "./recipe";
import { textLine } from "./textLine";

/** The bar: 76px at least, across its column, its top edge in its mode's colour; its content (`layout`) centred in its height. */
const bar = recipe({
  base: "flex min-h-19 items-center border-t-2 px-5 py-3",
  variants: {
    mode: {
      staged: "border-attention bg-attention-tint",
      applied: "border-success bg-surface-panel",
      undone: "border-success bg-surface-panel",
      failed: "border-danger bg-danger-tint",
    },
  },
  defaults: { mode: "staged" },
});

const heading = recipe({
  base: "font-mono text-sm tracking-widest uppercase outline-none",
  variants: { mode: { staged: "text-attention", applied: "text-success", undone: "text-success", failed: "text-danger" } },
  defaults: { mode: "staged" },
});

/**
 * The bar's content, in the DOM order words, buttons, Dismiss, so the keys go as a desktop shows
 * it; up to the container's 6xl (1152px), as the section's content above it (`Dialog.Main`). At
 * the wide breakpoint one row: the words, the buttons, Dismiss. Below it the grid places Dismiss
 * beside the words (its row, its own column) and the buttons under both, by layout alone.
 */
const layout = recipe({
  base: "grid max-w-6xl min-w-0 flex-1 items-start gap-3 wide:items-center wide:gap-x-5",
  variants: {
    dismiss: {
      with: "grid-cols-[minmax(0,1fr)_auto] wide:grid-cols-[minmax(0,1fr)_auto_auto]",
      without: "grid-cols-1 wide:grid-cols-[minmax(0,1fr)_auto]",
    },
  },
  defaults: { dismiss: "without" },
});

/** The words: the first column of the first row. */
const words = recipe({ base: "col-start-1 row-start-1 flex min-w-0 flex-col gap-1", variants: {}, defaults: {} });

/** Dismiss: beside the words below the wide breakpoint, after the buttons at it. */
const dismissPlace = recipe({ base: "col-start-2 row-start-1 wide:col-start-3", variants: {}, defaults: {} });

/** The bar's buttons: equal columns under the words on the phone, 48px tall; on the right of them on a desktop. */
const buttons = recipe({ base: "col-span-full grid auto-cols-fr grid-flow-col gap-2 wide:col-span-1 wide:col-start-2 wide:row-start-1 wide:flex", variants: {}, defaults: {} });

/**
 * A bar's button, in the colour of what it acts on: `staged` outlined in gold (Discard), `apply`
 * filled gold (Apply, Try again), `undo` outlined in green. Busy, Apply keeps the focus and its
 * place (`aria-disabled`) and says it is applying.
 */
const action = recipe({
  base: `min-h-11 cursor-pointer border px-3.5 font-mono text-sm/[normal] tracking-wider uppercase max-wide:min-h-12 ${FOCUS_RING} aria-disabled:cursor-not-allowed aria-disabled:border-edge aria-disabled:bg-transparent aria-disabled:text-fg-muted`,
  variants: {
    look: {
      discard: `border-attention bg-transparent text-attention hover:not-aria-disabled:bg-attention-tint ${PRESSED.attention}`,
      apply: `border-attention bg-attention text-fg-on-fill ${PRESSED.filled}`,
      undo: `border-success bg-transparent text-success hover:not-aria-disabled:border-success-dim ${PRESSED.success}`,
    },
  },
  defaults: { look: "discard" },
});

export type ApplyBarChange = Pick<Change, "label" | "from" | "to" | "consequence" | "gone">;

export type ApplyBarProps = Omit<ComponentProps<"section">, "className" | "style" | "children" | "aria-labelledby"> & {
  /** `staged` waits for Apply, `applied` offers Undo, `undone` shows an Undo's result (no Undo of it), `failed` names why and offers Try again. */
  mode: "staged" | "applied" | "undone" | "failed";
  /** Its heading, the caller's words ("2 changes not applied", "The engine refused 1 of 2"). */
  heading: string;
  /** The changes it names: staged, applied or undone, or still staged after the refusal. */
  changes: readonly ApplyBarChange[];
  /** Lines under the heading: why an Apply stopped (red), or what an Undo kept (gold); none by default. */
  notes: readonly string[];
  /** An Apply or Undo is under way: its button says so and takes no press; Discard stays live. */
  busy: boolean;
  /** `applied` has something Undo can send back; without it there is no Undo. */
  undoable: boolean;
  onApply(): void;
  onDiscard(): void;
  onUndo(): void;
  /**
   * Hides a bar that only reports (`applied`, `undone`): an icon button named Dismiss with its
   * tip; none by default (a staged or failed bar, which only Apply or Discard end, or a run that waits).
   */
  onDismiss?: (() => void) | null;
};

/** "label: from → to (consequence)", or "label: no longer applies". */
function ChangeText({ change }: { change: ApplyBarChange }) {
  if (change.gone) {
    return <>{`${change.label}: no longer applies`}</>;
  }
  return (
    <>
      {`${change.label}: ${change.from} → ${change.to}`}
      {change.consequence === null ? null : (
        <>
          {" "}
          <span data-part="consequence" className="text-attention">{`(${change.consequence})`}</span>
        </>
      )}
    </>
  );
}

/**
 * Settings' Apply bar (`data-part="apply-bar"`), a region named by its heading, in four modes:
 * `staged` (gold: Discard and Apply N), `applied` (green: Undo, while `undoable`), `undone` (green:
 * an Undo's result, which no Undo follows) and `failed` (red: its notes, Discard and Try again).
 * The heading and notes are the caller's words. The changes read "label: from → to" joined by
 * " · ", a consequence in gold in brackets. The buttons carry `apply-settings`, `discard-settings`
 * and `undo-settings`; with `onDismiss`, an icon button named Dismiss (`dismiss-settings-bar`)
 * ends the bar, beside the heading on the phone. The heading takes a focus by script (`tabIndex=-1`),
 * where a press that took its button away leaves it.
 */
export function ApplyBar({ mode, heading: title, changes, notes, busy, undoable, onApply, onDiscard, onUndo, onDismiss = null, ...section }: ApplyBarProps) {
  const headingId = useId();
  return (
    <section {...section} aria-labelledby={headingId} data-part="apply-bar" data-mode={mode} className={bar({ mode })}>
      <div className={layout({ dismiss: onDismiss === null ? "without" : "with" })}>
        <div aria-live="polite" className={words()}>
          <p id={headingId} data-part="heading" tabIndex={-1} className={heading({ mode })}>
            {title}
          </p>
          {notes.map((note) => (
            <p key={note} data-part="reason" className={textLine({ tone: mode === "failed" ? "danger" : "attention" })}>
              {note}
            </p>
          ))}
          {changes.length === 0 ? null : (
            <p data-part="summary" className={textLine()}>
              {changes.map((change, index) => (
                // A label can repeat across repositories: the change's place is its key.
                <Fragment key={index}>
                  {index === 0 ? null : " · "}
                  <ChangeText change={change} />
                </Fragment>
              ))}
            </p>
          )}
        </div>
        {/* Keyed by what each does: React never turns a pressed Undo into Discard, which would keep the focus on a button the user never pressed. */}
        <div className={buttons()}>
          {mode === "applied" || mode === "undone" ? (
            mode === "applied" && undoable ? (
              <BarButton key="undo" look="undo" action="undo-settings" busy={busy} busyLabel="Undoing…" onPress={onUndo}>
                Undo
              </BarButton>
            ) : null
          ) : (
            <>
              <BarButton key="discard" look="discard" action="discard-settings" busy={false} busyLabel="" onPress={onDiscard}>
                Discard
              </BarButton>
              <BarButton key="apply" look="apply" action="apply-settings" busy={busy} busyLabel="Applying…" onPress={onApply}>
                {mode === "staged" ? `Apply ${changes.length}` : "Try again"}
              </BarButton>
            </>
          )}
        </div>
        {onDismiss === null ? null : (
          <div className={dismissPlace()}>
            <IconButton aria-label="Dismiss" data-action="dismiss-settings-bar" icon={<DismissIcon />} onClick={onDismiss} />
          </div>
        )}
      </div>
    </section>
  );
}

/** Dismiss's cross, 20px. */
function DismissIcon() {
  return (
    <LineIcon size={20}>
      <path d="M6 6l12 12M18 6L6 18" />
    </LineIcon>
  );
}

function BarButton({ look, action: name, busy, busyLabel, onPress, children }: { look: "discard" | "apply" | "undo"; action: string; busy: boolean; busyLabel: string; onPress(): void; children: string }) {
  return (
    <button
      type="button"
      data-action={name}
      aria-disabled={busy ? true : undefined}
      className={action({ look })}
      onClick={() => {
        if (!busy) {
          onPress();
        }
      }}
    >
      {busy ? busyLabel : children}
    </button>
  );
}
