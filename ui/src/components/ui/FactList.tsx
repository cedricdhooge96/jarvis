import { createContext, Fragment, use, type ComponentProps, type ReactNode } from "react";
import { recipe } from "./recipe";

/*
 * A card's facts as a `dl`: `boxed` is the QA card's `.qa-env`, terms
 * and values in a bordered two-column grid; `rows` is the permission card's `.perm-facts`
 * (1895-1923), one `div` per fact with no box; `wrap` is a host card's facts (Settings
 * Task 8), side by side, each its term over its value, wrapping under one another on a short line;
 * `panel` is About's facts (Settings Task 10), each its term over its value in a bordered panel,
 * as many 18rem columns a row as fit (three in 1440's Settings, more on an ultra-wide window, one on a phone); `marked` is the setup card's rows (board 3.5), each
 * its term, then its value and a mark (where the value comes from) in one cell: the mark at the first line's end, a
 * long value wrapping inside its own box (Ruling R47 of P4). In `boxed`, `rows` and `marked` a term sits on
 * the first line of its value (one baseline): the term's mono caption is smaller than the value's
 * face, so tops aligned would set it higher than the words it names.
 */
const factList = recipe({
  base: "m-0 text-sm/[inherit]",
  variants: {
    look: {
      boxed: "grid grid-cols-[88px_minmax(0,1fr)] items-baseline gap-x-3 gap-y-1.5 border border-edge bg-surface-field px-3 py-2.5",
      rows: "flex flex-col gap-1",
      wrap: "flex flex-wrap gap-x-6 gap-y-2",
      // As many 18rem columns as fit (issue #60): three in 1440's Settings, more on an ultra-wide window, one on a phone.
      panel: "grid grid-cols-[repeat(auto-fill,minmax(min(100%,--spacing(72)),1fr))] gap-x-6 gap-y-3 border border-edge bg-surface-field p-3",
      marked: "grid grid-cols-[88px_minmax(0,1fr)] items-baseline gap-x-2.5 gap-y-2.5 wide:grid-cols-[110px_minmax(0,1fr)]",
    },
  },
  defaults: { look: "rows" },
});

/** A fact's `div` (none in the boxed grid): its term beside its value in a row, over it in a wrap or a panel. */
const fact = recipe({
  base: "flex min-w-0",
  variants: {
    look: { rows: "items-baseline gap-2", wrap: "flex-col gap-0.5", panel: "flex-col gap-0.5" },
    // `row`: the fact takes the whole row of a panel's grid (About's data folder and log path, P5-R30).
    width: { cell: "", row: "col-span-full" },
  },
  defaults: { look: "rows", width: "cell" },
});

/** `dt`: a mono caption; in a row it takes the grid's 88px column itself. */
const termLook = recipe({
  base: "font-mono text-xs tracking-widest text-fg-muted uppercase",
  variants: { look: { boxed: "", rows: "w-22 flex-none", wrap: "", panel: "", marked: "" } },
  defaults: { look: "rows" },
});

/** `dd`: running text, or a value in the mono face (`dd.m`, the QA card's build and login); in the text's colour, muted (none) or gold (it needs the user). */
const value = recipe({
  base: "m-0 min-w-0",
  variants: {
    // A path breaks at its separators (`<wbr>` after each), inside a name only when that name alone is too wide.
    kind: { text: "[overflow-wrap:anywhere]", code: "font-mono [overflow-wrap:anywhere]", path: "font-mono [overflow-wrap:break-word]" },
    tone: { plain: "", muted: "text-fg-muted", attention: "text-attention" },
  },
  defaults: { kind: "text", tone: "plain" },
});

/**
 * The `marked` look's cell: the value and its mark on one line, the mark at the line's end; a long value wraps inside its
 * own box, so the mark stays at the right of the first line (board 3.5, Ruling R47 of P4).
 */
const markedCell = recipe({ base: "flex items-baseline gap-x-2.5", variants: {}, defaults: {} });
const markedValue = recipe({ base: "min-w-0 flex-1", variants: {}, defaults: {} });
const markSlot = recipe({ base: "ml-auto", variants: {}, defaults: {} });

/** A path with a break opportunity after each separator. */
function pathParts(path: string): ReactNode {
  return path.split(/(?<=[/\\])/).map((part, index) => (
    <Fragment key={index}>
      {index === 0 ? null : <wbr />}
      {part}
    </Fragment>
  ));
}

type Look = "boxed" | "rows" | "wrap" | "panel" | "marked";

const LookContext = createContext<Look | null>(null);

export type FactListProps = Omit<ComponentProps<"dl">, "className" | "style" | "children"> & { look: Look; children: ReactNode };

function FactListRoot({ look, children, ...list }: FactListProps) {
  return (
    <LookContext value={look}>
      <dl {...list} className={factList({ look })}>
        {children}
      </dl>
    </LookContext>
  );
}

export type FactListItemProps = {
  term: string;
  /** `code` sets the value in the mono face; `path` too, breaking at its separators (a folder, a log file). */
  kind?: "text" | "code" | "path";
  /** The value's colour: the text's (default), `muted` (a value that is none) or `attention` (one that needs the user). */
  tone?: "plain" | "muted" | "attention";
  /** In the `marked` look, what shows at the line's end (a `MonoChip.Source`); the other looks have no place for it. */
  mark?: ReactNode;
  /** `cell` (default), or `row`: the fact takes the whole row of a panel (a long path, P5-R30). */
  width?: "cell" | "row";
  children: ReactNode;
};

/** A path on a line of its own inside a fact's value, breaking at its separators (a tool's place under its term). */
function FactListPath({ children }: { children: string }) {
  return <span className={pathLine()}>{pathParts(children)}</span>;
}

const pathLine = recipe({ base: "block font-mono [overflow-wrap:break-word]", variants: {}, defaults: {} });

/** One fact: its term and its value. */
function FactListItem({ term, kind = "text", tone = "plain", mark, width = "cell", children }: FactListItemProps) {
  const look = use(LookContext);
  if (look === null) {
    throw new Error("FactList.Item is used outside a FactList");
  }
  if (mark !== undefined && look !== "marked") {
    throw new Error(`FactList.Item's mark needs the marked look, not ${look}`);
  }
  const shown = kind === "path" && typeof children === "string" ? pathParts(children) : children;
  if (look === "marked") {
    return (
      <>
        <dt className={termLook({ look })}>{term}</dt>
        <dd className={`${value({ kind, tone })} ${markedCell()}`}>
          <span className={markedValue()} data-part="value">
            {shown}
          </span>
          {mark === undefined ? null : <span className={markSlot()}>{mark}</span>}
        </dd>
      </>
    );
  }
  if (look === "boxed") {
    return (
      <>
        <dt className={termLook({ look })}>{term}</dt>
        <dd className={value({ kind, tone })}>{shown}</dd>
      </>
    );
  }
  return (
    <div className={fact({ look, width })}>
      <dt className={termLook({ look })}>{term}</dt>
      <dd className={value({ kind, tone })}>{shown}</dd>
    </div>
  );
}

/** A card's facts: `FactList.Item`s, boxed (the QA env), in rows (the permission facts), wrapping (a host's), in a panel (About's) or marked (the setup card's). */
export const FactList = Object.assign(FactListRoot, { Item: FactListItem, Path: FactListPath });
