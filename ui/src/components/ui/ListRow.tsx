import { createContext, use, useId, useState, type ComponentProps, type ReactNode } from "react";
import type { AskKind } from "../../model/ask";
import { recipe } from "./recipe";
import { FOCUS_RING_INSET } from "./focusRing";
import { QUESTION_FRAME, QUESTION_INK } from "./questionFrame";
import { PRESSED } from "./pressed";

/*
 * A closed Question's one-line row, which expands to its
 * read-only card. `article.row > div.row-fold > button.row-toggle`, then, while expanded,
 * `div.row-detail > div.row-detail-inner`. A row that just closed folds in (`.row.fold-in`).
 */
const row = recipe({
  base: "grid grid-rows-[1fr_auto] border bg-surface-panel",
  variants: {
    /*
     * A closed Question's row wears its card's frame in its card's tone (`QUESTION_FRAME`, the one the card wears:
     * the user, after 3c, "doesn't remain its styling and color"), on the panel's ground, never the card's tint,
     * so it still reads as a closed row and cannot pass for an open card. `plain`, a row that is no Question's, has
     * the panel's edge.
     */
    kind: {
      plain: "border-edge",
      ...QUESTION_FRAME,
    },
    folding: {
      no: "",
      yes: "animate-fold-in motion-reduce:animate-none",
    },
  },
  defaults: { kind: "plain", folding: "no" },
});

/*
 * `.row-detail`, which unfolds (`.row-detail.unfold`) only when the head's click opened it,
 * so a row kept open that
 * mounts again (another Item selected, then this one) shows its detail without replaying it.
 */
const detail = recipe({
  base: "grid grid-rows-[1fr]",
  variants: {
    unfolding: {
      no: "",
      yes: "animate-unfold motion-reduce:animate-none",
    },
  },
  defaults: { unfolding: "no" },
});

/*
 * The toggle's lines sit in the middle of its 44px touch target (`content-center`: its lines keep
 * their own height, the spare height split above and below), each line's parts on one baseline.
 * The heading takes the line, the relay at its end; a relay too long to sit beside the heading wraps
 * to its own line under it (a refused answer's note on a phone), so the heading keeps its line.
 */
const TOGGLE =
  `group/row flex min-h-11 w-full cursor-pointer flex-wrap content-center items-baseline gap-x-3 gap-y-0.5 border-0 bg-transparent px-3 py-2 text-left font-body text-sm/[normal] text-fg ${PRESSED.tint} ${FOCUS_RING_INSET}`;
/*
 * The heading's mark says what a press does: "+ " opens, "- " folds (`.row-head::before`). A toned row's heading
 * and mark are in its kind's ink (`QUESTION_INK`, the mark inherits it), as its card's head is; the hover is every row's.
 */
const headingLook = recipe({
  base: "min-w-0 flex-auto font-mono text-xs tracking-wider uppercase group-hover/row:text-accent-hover before:content-['+_'] group-aria-expanded/row:before:content-['-_']",
  variants: {
    kind: {
      plain: "text-fg-muted before:text-accent",
      ...QUESTION_INK,
    },
  },
  defaults: { kind: "plain" },
});
const RELAY = "min-w-0 font-mono text-xs text-accent [overflow-wrap:anywhere]";
/** The answer: one line cut with an ellipsis on a desktop (whole in its tooltip), whole on the phone, which has no hover. */
const ANSWER = "min-w-0 basis-full overflow-hidden text-ellipsis whitespace-nowrap max-wide:whitespace-normal max-wide:[overflow-wrap:anywhere]";

/** A row's kind: a closed Question's, its card's (the model's `AskKind`), or `plain` for a row that is no Question's. */
type RowKind = AskKind | "plain";

type RowState = { kind: RowKind; expanded: boolean; onToggle(): void; detailId: string; unfolding: boolean };

const RowContext = createContext<RowState | null>(null);

function useRow(part: string): RowState {
  const state = use(RowContext);
  if (state === null) {
    throw new Error(`ListRow.${part} is used outside a ListRow`);
  }
  return state;
}

export type ListRowProps = Omit<ComponentProps<"article">, "className" | "style"> & {
  /** Whether the row shows its detail. */
  expanded: boolean;
  onToggle(): void;
  /** The row just closed and folds in. */
  folding: boolean;
  /** A closed Question's card kind (`question`, `qa`, `permission`, …), or `plain` (the default) for a row that is no Question's. */
  kind?: RowKind;
};

function ListRowRoot({ expanded, onToggle, folding, kind = "plain", children, ...article }: ListRowProps) {
  const detailId = useId();
  // Set by the head's click alone, so a row that mounts open starts without it.
  const [unfolding, setUnfolding] = useState(false);
  const toggle = () => {
    setUnfolding(!expanded);
    onToggle();
  };
  return (
    <RowContext value={{ kind, expanded, onToggle: toggle, detailId, unfolding }}>
      <article {...article} className={row({ kind, folding: folding ? "yes" : "no" })}>
        {children}
      </article>
    </RowContext>
  );
}

export type ListRowHeadProps = Omit<ComponentProps<"button">, "className" | "style" | "children" | "type" | "onClick"> & {
  /** The row's heading (`.row-head`), marked "+ " or "- ". */
  heading: ReactNode;
  /** Where the answer stands with Jarvis (`.row-relay`), when it says something. */
  relay?: ReactNode;
  /** The answer, cut to one line on a desktop (`.row-answer`), its whole text the title; whole on the phone. None (a dismissed Question's) leaves no second line. */
  answer: string;
};

/** The row's toggle: its heading, relay and answer. */
function ListRowHead({ heading, relay, answer, ...button }: ListRowHeadProps) {
  const { kind, expanded, onToggle, detailId } = useRow("Head");
  return (
    <div className="min-h-0 overflow-hidden">
      <button
        type="button"
        {...button}
        aria-expanded={expanded}
        aria-controls={expanded ? detailId : undefined}
        className={TOGGLE}
        onClick={onToggle}
      >
        <span className={headingLook({ kind })}>{heading}</span>
        {relay ? <span className={RELAY}>{relay}</span> : null}
        {answer ? (
          <span className={ANSWER} title={answer}>
            {answer}
          </span>
        ) : null}
      </button>
    </div>
  );
}

/** The detail under the toggle, shown while the row is expanded; it unfolds as the head's click opens it (`.row-detail.unfold`). */
function ListRowDetail({ children }: { children: ReactNode }) {
  const { expanded, detailId, unfolding } = useRow("Detail");
  if (!expanded) {
    return null;
  }
  return (
    <div className={detail({ unfolding: unfolding ? "yes" : "no" })} id={detailId}>
      <div className="min-h-0 overflow-hidden px-3 pb-3">{children}</div>
    </div>
  );
}

/** A closed Question's row: `ListRow.Head` toggles it, `ListRow.Detail` is what it opens. */
export const ListRow = Object.assign(ListRowRoot, { Head: ListRowHead, Detail: ListRowDetail });
