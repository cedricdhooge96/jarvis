import type { ComponentProps, ReactNode, Ref } from "react";
import { Mark, type MarkProps } from "./Mark";
import { Label, type LabelProps } from "./Label";
import { recipe } from "./recipe";
import { textLine } from "./textLine";
import { FIT_COLUMNS } from "./gridColumns";
import { FOCUS_RING } from "./focusRing";

const PANEL = "flex flex-col gap-2 bg-surface-page p-3 text-sm/[inherit] max-wide:text-sm";

/**
 * `.tldr`: a bordered panel on the field colour. It can hold the focus home (`tabIndex={-1}`,
 * `data-focus-home`), so its focus ring is the panel's (`.tldr-panel:focus-visible`). As a
 * `pre` it holds log lines as they are (the engine banner's stderr tail), scrolled past twelve.
 * As a `form` it is the start screen's `.start-form`: on the panel colour, 20px in (14px on the
 * phone), the whole width of its column.
 */
const pane = recipe({
  base: `border border-edge ${FOCUS_RING}`,
  variants: {
    as: {
      section: PANEL,
      div: PANEL,
      pre: "max-h-[12em] overflow-auto bg-surface-field p-2 font-mono text-xs whitespace-pre-wrap text-fg-muted",
      form: "flex flex-col gap-3 self-stretch bg-surface-panel p-5 max-wide:p-3.5",
    },
  },
  defaults: { as: "section" },
});

type Shared = Omit<ComponentProps<"section">, "className" | "style" | "ref"> & { ref?: Ref<HTMLElement> };
type FormShared = Omit<ComponentProps<"form">, "className" | "style" | "ref"> & { ref?: Ref<HTMLFormElement> };

export type PaneProps =
  /** A landmark section (the Item and Request panels): it must be named. */
  | (Shared & { as?: "section"; "aria-label": string })
  /** The same panel inside another region (a question card's tldr box): no landmark. */
  | (Shared & { as: "div" })
  /** Log lines kept as they are (the engine banner's stderr tail): no landmark. */
  | (Shared & { as: "pre" })
  /** A panel that is a form (the start screen's): its fields and its submit. */
  | (FormShared & { as: "form" });

function PaneRoot(props: PaneProps) {
  if (props.as === "form") {
    const { as, ref, ...form } = props;
    return <form ref={ref} {...form} className={pane({ as })} />;
  }
  const { as: Tag = "section", ref, ...rest } = props;
  return <Tag ref={ref as Ref<HTMLDivElement & HTMLPreElement>} {...rest} className={pane({ as: Tag })} />;
}

/** Board 3.6's panel of what is chosen beside a list (a step's panel): the accent's edge on the panel's ground. */
const selected = recipe({ base: "min-w-0 border border-accent bg-surface-panel p-4", variants: {}, defaults: {} });

/** The panel of the entry chosen in a list beside it (the flow builder's step panel, user-flow P4 Task 13). */
function PaneSelected(div: Omit<ComponentProps<"div">, "className" | "style">) {
  return <div {...div} className={selected()} />;
}

/** The pane's caption (`.tldr > .label`). */
function PaneLabel(props: Omit<LabelProps, "as">) {
  return <Label {...props} />;
}

/** `.tldr-status` with `.tone-<tone>`: the panel's state line, a mono line in its tone. */
const status = recipe({
  base: "font-mono text-xs tracking-wider max-wide:text-sm/[inherit]",
  variants: {
    tone: {
      danger: "text-danger",
      muted: "text-fg-muted",
    },
  },
  defaults: { tone: "muted" },
});

export type PaneStatusProps = {
  tone: "danger" | "muted";
  /** The state word, in capitals (`.status-word`). */
  word: string;
  /** Why, after " · ", when there is something to say. */
  detail?: string | null;
};

/** The panel's state line: "REJECTED · No clone of acme/other". */
function PaneStatus({ tone, word, detail }: PaneStatusProps) {
  return (
    <p className={status({ tone })}>
      <span className="tracking-widest uppercase">{word}</span>
      {detail ? ` · ${detail}` : ""}
    </p>
  );
}

export type PaneNoteProps = Omit<ComponentProps<"p">, "className" | "style"> & {
  tone: "plain" | "attention" | "danger" | "muted" | "success";
  /** `normal` (default) 14px; `small` 12px under a title, 14px on a phone (board 0.1's `.ev`). */
  size?: "normal" | "small";
};

/**
 * A line of the panel's body text in its tone (`textLine`): the start screen's `.start-status`
 * (hidden while it says nothing, `:empty`), its muted workflow notes
 * (`.start-workflow p`) and a card's attach error (`.attach-error`). `plain` keeps the panel's
 * colour. "Queued 09:20: epic acme/demo#100.", "Resolved when Jarvis starts." `small`: a line under a title (board
 * 0.1's "What holds work now" rows: "waits for free disk on build-box").
 */
function PaneNote({ tone, size = "normal", ...paragraph }: PaneNoteProps) {
  return <p {...paragraph} className={textLine({ size, tone, whenEmpty: "hidden" })} />;
}

/** `Pane.Actions`' looks: `ruled` under a rule at the line's start; `step` a step's controls at the line's end. */
const paneActions = recipe({
  base: "flex flex-wrap items-center gap-2 max-wide:*:flex-[1_1_auto]",
  variants: { look: { ruled: "border-t border-edge pt-2", step: "justify-end" } },
  defaults: { look: "ruled" },
});

/**
 * The panel's buttons (`.tldr-actions`): a wrapping row. On the phone each button is as wide as its words and the room
 * left is shared out; the row wraps before a label does (parity M3: "Message the agent" keeps one line). `ruled`
 * (default) under a rule at the line's start; `step` at the line's end with no rule: a setup screen's Re-check, Skip and
 * Continue (boards 3.1, 3.4; parity N3).
 */
function PaneActions({ look = "ruled", ...props }: Omit<ComponentProps<"div">, "className" | "style"> & { look?: "ruled" | "step" }) {
  return <div {...props} className={paneActions({ look })} />;
}

/**
 * The list's columns: one, two side by side at the wide breakpoint (a host test's eight steps), or as many as fit
 * (`fit`, `FIT_COLUMNS`: Settings' machine cards, issue #60), each item its own height.
 */
const list = recipe({
  base: "grid gap-2",
  variants: { columns: { one: "", two: "wide:grid-cols-2 wide:gap-x-6", fit: `items-start gap-x-3 gap-y-3 ${FIT_COLUMNS}` } },
  defaults: { columns: "one" },
});

/**
 * The list of a Settings section's rows (Ruling C25: Hosts among them), 8px apart; `columns="two"` pairs them on a
 * desktop, `columns="fit"` lays them two side by side on a wide window (one on a phone and at 1440, never more than two).
 */
function PaneList({ ref, columns = "one", ...rest }: Omit<ComponentProps<"ul">, "className" | "style" | "ref"> & { ref?: Ref<HTMLUListElement>; columns?: "one" | "two" | "fit" }) {
  return <ul ref={ref} {...rest} className={list({ columns })} />;
}

/**
 * One row of a `Pane.List`: a list item holding a pane without a landmark. `min-w-0` lets the grid's
 * column keep to its container: an input's own width would widen it past a narrow dialog.
 */
function PaneRow(props: Omit<ComponentProps<"div">, "className" | "style">) {
  return (
    <li className="min-w-0">
      <div {...props} className={pane({ as: "div" })} />
    </li>
  );
}

/**
 * The log's columns, shared by every line through a subgrid (issue #135): the time (44px at least, the board's 42 holds
 * no "10:42" at 12px), the mark, the words, then the chip a message may have. Each column is as wide as its widest
 * cell in the whole log, so a "Wed 23:42" above a "10:19" cannot move the words of either.
 */
const LOG_COLUMNS = "grid-cols-[minmax(2.75rem,auto)_auto_minmax(0,1fr)_auto] gap-x-2.5";

/** The lines of a log (an Item's history), oldest first: the keyboard scrolls it, past five and a half rows on a desktop. */
function PaneLog({ ref, ...list }: Omit<ComponentProps<"ol">, "className" | "style" | "ref" | "tabIndex"> & { ref?: Ref<HTMLOListElement> }) {
  return (
    <ol
      ref={ref}
      tabIndex={0}
      {...list}
      className={`m-0 grid list-none p-0 ${LOG_COLUMNS} ${FOCUS_RING} wide:max-h-40 wide:overflow-y-auto wide:scrollbar-thin`}
    />
  );
}

/** Board 6.2's history row: a 1px rule above, 6px above and below, the parts 10px apart. */
const LOG_LINE = "col-span-full grid grid-cols-subgrid items-baseline border-t border-edge py-1.5 text-xs";

/** The row's time: the board's `.lbl`, in the log's first column (it grows to the widest time, one with a day or a date). */
const LOG_TIME = "font-mono tracking-widest whitespace-nowrap text-fg-muted uppercase";

export type PaneLogLineProps = {
  /** "10:42", "Wed 10:42". */
  time: string;
  /** Its words: the line, a message. */
  children: ReactNode;
  /** After the words: a message's state chip. */
  after?: ReactNode;
  /** The caller's hooks (`data-kind`), on the row. */
  [data: `data-${string}`]: string | undefined;
} & MarkProps;

/**
 * One line of a `Pane.Log` (board 6.2's history row): the time as a mono label, the mark (`Mark`: ✓, ✗ or an
 * empty place of the same width), the words in the body face. Spaces sit between the parts for assistive
 * technology and the text; the row's gaps are what the eye sees.
 */
function PaneLogLine({ time, children, after, mark, word, ...data }: PaneLogLineProps) {
  return (
    <li {...data} className={LOG_LINE}>
      <time className={LOG_TIME}>{time}</time> {mark === null ? <Mark mark={null} /> : <Mark mark={mark} word={word} />}{" "}
      {/* Without a chip the words take the chip's column too, so they end at the row's edge. */}
      <span className={`min-w-0 [overflow-wrap:anywhere] ${after ? "" : "col-span-2"}`} data-part="words">
        {children}
      </span>
      {after ? (
        <>
          {" "}
          {/* Never shrunk or broken inside its word (issue #38): the words wrap, not the chip. */}
          <span className="whitespace-nowrap [overflow-wrap:normal]" data-part="after">
            {after}
          </span>
        </>
      ) : null}
    </li>
  );
}

export type PaneHeadProps = Omit<ComponentProps<"div">, "className" | "style" | "children"> & {
  /** What the panel is: "Preview · nothing runs". */
  label: string;
  /** Its fact at the line's other end: "flow: Feature". */
  aside: string;
};

/** Board 3.7's `.top`: the panel's label and its fact in the accent's mono capitals, at the line's two ends (they wrap on a phone). */
function PaneHead({ label, aside, ...div }: PaneHeadProps) {
  return (
    <div {...div} className="flex flex-wrap justify-between gap-x-6">
      <Label tone="accent">{label}</Label>
      <Label tone="accent">{aside}</Label>
    </div>
  );
}

/** The panel's title (board 3.7's `h3`: the issue it reads), bold in the body face, a long word breaking anywhere. */
function PaneTitle({ children }: { children: ReactNode }) {
  return <h3 className="text-base font-semibold [overflow-wrap:anywhere]">{children}</h3>;
}

/**
 * A labelled panel section, with `Pane.Label` for its caption, `Pane.Status` for its state line,
 * `Pane.Note` for a line of text in a tone and `Pane.Actions` for its buttons; `Pane.List` and
 * `Pane.Row` for a list of panes; `Pane.Log` for a log's lines, each a `Pane.LogLine`; `Pane.Head` and `Pane.Title` for
 * a panel's head line and title (board 3.7).
 */
export const Pane = Object.assign(PaneRoot, { Selected: PaneSelected,
  Head: PaneHead,
  Title: PaneTitle,
  Label: PaneLabel,
  Status: PaneStatus,
  Note: PaneNote,
  Actions: PaneActions,
  List: PaneList,
  Row: PaneRow,
  Log: PaneLog,
  LogLine: PaneLogLine,
});
