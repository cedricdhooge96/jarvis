import { useId, type ComponentProps, type CSSProperties, type ReactNode } from "react";
import { arrivesWith, cellGroup, phoneSub, type CellState, type CellWord } from "../../model/cell";
import type { CustomProperties } from "../../model/geometry";
import { recipe } from "./recipe";
import { NARROW_ONLY, WIDE_ONLY } from "./shown";

/**
 * Each state word's class (board 0.1). In `index.css` a state class sets the cell's four custom properties
 * (`--cell-fill`, `--cell-ink`, `--cell-ring`, `--cell-ring-width`) and nothing else; the frame, the hex's fill and
 * the word read them, and the motion rules key on the class. CHAINED, UMBRELLA, RESUME and UNKNOWN wear TODO's look (R9).
 */
const STATE_CLASSES = {
  "START?": "cell-start",
  QUESTION: "cell-question",
  "REVIEW?": "cell-review",
  PERMISSION: "cell-permission",
  PLAN: "cell-plan",
  REPORT: "cell-report",
  DESIGN: "cell-design",
  QA: "cell-qa",
  "MERGE?": "cell-merge",
  WORKING: "cell-working",
  // Issue #102: a session alive that runs no turn only holds its place: HELD's waiting look (no board draws it yet).
  IDLE: "cell-held",
  STARTING: "cell-starting",
  "PR · CI": "cell-pr",
  "ON OTHERS": "cell-others",
  // Issue #128 (no board draws these yet): the approved PR's merge is yours, MERGE?'s gold; a conflict and requested
  // changes are Jarvis's fix, PR · CI's cyan; a reviewer's wait is ON OTHERS' look.
  APPROVED: "cell-merge",
  CONFLICT: "cell-pr",
  "CHANGES REQUESTED": "cell-pr",
  "WAITING FOR": "cell-others",
  // Ruling R3 of P4: the PR waits for the user's merge on GitHub; board 0.1's waiting look (HELD's slate ring), still.
  "WAITS FOR MERGE": "cell-held",
  TODO: "cell-todo",
  HELD: "cell-held",
  BLOCKED: "cell-blocked",
  "MACHINE DOWN": "cell-down",
  MERGED: "cell-merged",
  SKIPPED: "cell-skipped",
  CHAINED: "cell-todo",
  UMBRELLA: "cell-todo",
  RESUME: "cell-todo",
  UNKNOWN: "cell-todo",
} as const satisfies Record<CellWord, string>;

/**
 * The frame's parts (`.cell-frame`): which a state draws. The outline (focus, a fold, a press) is every cell's; the
 * selection's line on its keyline (`.cell-selection`, outside the ring) only a selected cell's.
 */
type Part = "glow" | "ring" | "orbit" | "hatch" | "flash" | "inner";

const ASK: readonly Part[] = ["glow", "ring"];
const RING: readonly Part[] = ["ring"];
const NONE: readonly Part[] = [];
/** An epic's (issue #63): the territory's edge as its ring, and its inner ring. */
const EPIC: readonly Part[] = ["ring", "inner"];

const PARTS: Record<(typeof STATE_CLASSES)[CellWord], readonly Part[]> = {
  "cell-start": ASK,
  "cell-question": ASK,
  "cell-review": ASK,
  "cell-permission": ASK,
  "cell-plan": ASK,
  "cell-report": ASK,
  "cell-design": ASK,
  "cell-qa": ASK,
  "cell-merge": ASK,
  "cell-working": ["ring", "orbit"],
  "cell-starting": RING,
  "cell-pr": NONE,
  "cell-others": RING,
  "cell-todo": NONE,
  "cell-held": RING,
  "cell-blocked": ["ring", "flash"],
  "cell-down": RING,
  "cell-merged": RING,
  "cell-skipped": NONE,
};

/** Scoped CSS on the cell wrapper (`index.css`): its state class, then its place and its one-shot motion. */
const hexCell = recipe({
  base: "cell",
  variants: {
    kind: { item: "", add: "add-tile", request: "is-request", epic: "cell-epic" },
    // The closed set of the twenty state words, each its one class.
    state: { none: "", ...STATE_CLASSES },
    selected: { no: "", yes: "is-selected" },
    arriving: { no: "", yes: "is-arriving" },
    shown: { always: "", wide: WIDE_ONLY, narrow: NARROW_ONLY },
    motion: { still: "", flip: "flip" },
    // An open phone fold, outlined in its word's tone (`.in-fold-*`): on the fold's own cell only.
    fold: { none: "", "todo-fold": "in-fold-todo", "merged-fold": "in-fold-merged" },
    // On an umbrella's territory (issue #45), an epic's own cell too: smaller in its tile, so the ground shows round it (`.on-ground`).
    ground: { none: "", territory: "on-ground" },
    // `peek`: a small cell in a row, not at a slot (`.is-peek`, board 7.6's folded hive): its number only.
    size: { full: "", peek: "is-peek" },
  },
  defaults: { kind: "item", state: "none", selected: "no", arriving: "no", shown: "always", motion: "still", fold: "none", ground: "none", size: "full" },
});

/** The add tile's points, which every frame polygon takes (`viewBox="0 0 150 130"`). */
const HEX_POINTS = "38.1,1 111.9,1 148.8,65 111.9,129 38.1,129 1.2,65";

/** An epic's inner ring (board P5-Flower): the tile at 80% round its middle. */
const INNER_POINTS = "45,13 105,13 135,65 105,117 45,117 15,65";

type Shared = Omit<ComponentProps<"div">, "className" | "style" | "data-word" | "data-sub" | "data-group"> & {
  shown?: "always" | "wide" | "narrow";
  /** Placement by custom properties only (`--x`, `--y`, `--px`, `--py`). */
  style?: CustomProperties;
  children: ReactNode;
};

export type HexCellProps = Shared &
  (
    | {
        kind?: "item";
        /** The cell's state (`cellState`): its look, and `data-word`, `data-sub` and `data-group` on the root. */
        state: CellState;
        /** The selected Item: the hover's lift and a 3px line on a keyline outside the state's ring, which stays (R13, issue #34). */
        selected?: boolean;
        /** It just flipped to BLOCKED or MERGED: the flash or the check's sweep plays once. */
        arriving?: boolean;
        /** Its word just changed: it plays `flip` once. */
        flipping?: boolean;
        /** On an open phone fold's own cell: its outline in the fold's tone. */
        fold?: "none" | "todo-fold" | "merged-fold";
        /** `territory`: on an umbrella's ground (issue #45), drawn smaller in its tile. */
        ground?: "none" | "territory";
        /** `full` (default): a hive cell at its slot; `peek`: a 52 by 46 cell in a row, its number only (board 7.6). */
        size?: "full" | "peek";
      }
    | {
        kind: "request";
        /** A rejected request wears BLOCKED's look, a pending one TODO's. */
        rejected: boolean;
        selected?: boolean;
      }
    | {
        /** An epic at the heart of its children (issue #63, board P5-Flower): on their ground, in its edge, with an inner ring. */
        kind: "epic";
        selected?: boolean;
      }
    | { kind: "add" }
  );

/** The frame over the hex: the state's parts, the selection's line, then the outline. A pattern's id is the cell's own (`useId`). */
function Frame({ parts, paused, selected }: { parts: readonly Part[]; paused: boolean; selected: boolean }) {
  const hatch = `${useId()}-hatch`;
  const has = (part: Part) => parts.includes(part);
  return (
    <svg className="cell-frame" viewBox="0 0 150 130" preserveAspectRatio="none" aria-hidden="true">
      {paused ? (
        <>
          <defs>
            <pattern id={hatch} width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
              <line className="cell-hatch-line" x1="0" y1="0" x2="0" y2="6" />
            </pattern>
          </defs>
          <polygon className="cell-hatch" points={HEX_POINTS} fill={`url(#${hatch})`} />
        </>
      ) : null}
      {has("glow") ? <polygon className="cell-glow" points={HEX_POINTS} vectorEffect="non-scaling-stroke" /> : null}
      {has("ring") ? <polygon className="cell-ring" points={HEX_POINTS} vectorEffect="non-scaling-stroke" /> : null}
      {has("flash") ? <polygon className="cell-flash" points={HEX_POINTS} /> : null}
      {has("inner") ? <polygon className="cell-epic-ring" points={INNER_POINTS} vectorEffect="non-scaling-stroke" /> : null}
      {has("orbit") ? <polygon className="cell-orbit" points={HEX_POINTS} pathLength="300" vectorEffect="non-scaling-stroke" /> : null}
      {selected ? (
        <>
          <polygon className="cell-selection-keyline" points={HEX_POINTS} vectorEffect="non-scaling-stroke" />
          <polygon className="cell-selection" points={HEX_POINTS} vectorEffect="non-scaling-stroke" />
        </>
      ) : null}
      <polygon className="cell-outline" points={HEX_POINTS} vectorEffect="non-scaling-stroke" />
    </svg>
  );
}

/**
 * One cell of the hive: the `Pressable` hex it holds, then its frame (`.cell-frame`), drawn over the hex in the
 * state's colours. Its root names its state for a spec to read: `data-word`, `data-sub` (absent with no second word)
 * and `data-group` (board 0.2's group; `data-state` is the reactor's).
 */
export function HexCell(props: HexCellProps) {
  if (props.kind === "add") {
    const { kind, shown, style, children, ...cell } = props;
    return (
      <div {...cell} className={hexCell({ kind, shown })} style={style as CSSProperties | undefined}>
        {children}
      </div>
    );
  }
  if (props.kind === "request") {
    const { kind, rejected, selected, shown, style, children, ...cell } = props;
    return (
      <div {...cell} className={hexCell({ kind, state: rejected ? "BLOCKED" : "TODO", selected: selected ? "yes" : "no", shown })} style={style as CSSProperties | undefined}>
        {children}
        <Frame parts={rejected ? RING : NONE} paused={false} selected={selected === true} />
      </div>
    );
  }
  if (props.kind === "epic") {
    const { kind, selected, shown, style, children, ...cell } = props;
    return (
      <div {...cell} className={hexCell({ kind, selected: selected ? "yes" : "no", shown, ground: "territory" })} style={style as CSSProperties | undefined}>
        {children}
        <Frame parts={EPIC} paused={false} selected={selected === true} />
      </div>
    );
  }
  const { kind, state, selected, arriving, flipping, fold, ground, size, shown, style, children, ...cell } = props;
  const name = STATE_CLASSES[state.word];
  return (
    <div
      {...cell}
      data-word={state.word}
      data-sub={state.sub ?? undefined}
      data-group={cellGroup(state.word)}
      className={hexCell({
        kind,
        state: state.word,
        selected: selected ? "yes" : "no",
        arriving: arriving && arrivesWith(state.word) ? "yes" : "no",
        shown,
        motion: flipping ? "flip" : "still",
        fold,
        ground,
        size,
      })}
      style={style as CSSProperties | undefined}
    >
      {children}
      {/* HELD · PAUSED wears the hatch (D6, board 6.6): its state says so, so no caller passes it. */}
      <Frame parts={PARTS[name]} paused={state.word === "HELD" && state.sub === "PAUSED"} selected={selected === true} />
    </div>
  );
}

/** The cell's state word, in the state's ink; `struck` is SKIPPED's line through it (board 0.1). */
const word = recipe({
  base: "word font-mono",
  variants: { struck: { no: "", yes: "line-through decoration-fg-muted decoration-1" } },
  defaults: { struck: "no" },
});

function Word({ struck, children }: { struck?: boolean; children: ReactNode }) {
  return <span className={word({ struck: struck ? "yes" : "no" })}>{children}</span>;
}

/** An epic's title (board P5-Flower): the cell's text, cut with an ellipsis after two lines. */
function Title({ children }: { children: string }) {
  return (
    <span data-part="title" className="line-clamp-2">
      {children}
    </span>
  );
}

/**
 * The second word: muted (R14, `text-xs`), on a desktop whole and on a phone one size smaller than the word, a long
 * one in its short form (D3, R21, `phoneSub`); or, in the state's ink and on a phone too, a lone "?" (R15; no cell
 * passes one today, since MERGE? already ends in "?", Ruling 2-R31, but a later number-only cell may, as board 7.6
 * draws it).
 */
const sub = recipe({
  base: "font-mono text-xs",
  variants: { tone: { muted: "text-fg-muted", ink: "word" } },
  defaults: { tone: "muted" },
});

function Sub({ tone, children }: { tone: "muted" | "ink"; children: string }) {
  const first = phoneSub(children);
  return (
    <span data-part="sub" className={sub({ tone })}>
      {first === children ? (
        children
      ) : (
        <>
          <span className={WIDE_ONLY}>{children}</span>
          <span className={NARROW_ONLY}>{first}</span>
        </>
      )}
    </span>
  );
}

/**
 * The CP badge of a cherry-pick (board 6.5): a small bordered `CP` at the cell's right edge, level with its middle on
 * a desktop; on a phone's narrower cell, lower and further in, so it clears the word and the mini ring.
 */
function Badge({ children }: { children: ReactNode }) {
  return (
    <span className="absolute top-1/2 right-2 -translate-y-1/2 max-wide:top-3/4 max-wide:right-3.5 border border-fg-muted bg-surface-field px-1 font-mono text-xs leading-tight text-fg">
      {children}
    </span>
  );
}

/** MERGED's check mark (board 0.1): drawn at rest, swept once when the cell arrives (`.is-arriving`). */
function Check() {
  return (
    <svg className="cell-check h-4 w-5" viewBox="0 0 17 13" aria-hidden="true">
      <path d="M1,6.6 l5,5 l10,-11" pathLength="1" vectorEffect="non-scaling-stroke" />
    </svg>
  );
}

/**
 * The batch mark under the number (D4, board 5.1: `E40`, `I12`, `LOOSE`): muted mono capitals, the sub-word's size. A
 * desktop shows it; a phone cell keeps its three lines (R21), and its batch chip says the batch.
 */
function Mark({ children }: { children: string }) {
  return (
    <span data-part="mark" className="font-mono text-xs/none tracking-wider text-fg-muted max-wide:hidden">
      {children}
    </span>
  );
}

/**
 * A cell's face that is no control (`span.hx`): a small cell in a list that shows an Item's state and number, and
 * does nothing when pressed (Limits and usage's held Items, board 5.16, P3 Task 17). `aria-label` names it as one image
 * ("HELD cell #31"); its words are the picture's, unread.
 */
function Face({ "aria-label": name, children }: { "aria-label": string; children: ReactNode }) {
  return (
    <span role="img" aria-label={name} className="hx cursor-default">
      {children}
    </span>
  );
}

HexCell.Word = Word;
HexCell.Title = Title;
HexCell.Face = Face;
HexCell.Sub = Sub;
HexCell.Badge = Badge;
HexCell.Check = Check;
HexCell.Mark = Mark;
