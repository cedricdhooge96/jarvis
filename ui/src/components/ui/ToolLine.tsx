import type { ComponentProps, ReactNode } from "react";
import type { CheckMark } from "../../model/mergeCard";
import { draftBox } from "./draftBox";
import { Mark } from "./Mark";
import { recipe } from "./recipe";

/*
 * A tool row (boards 3.3 and 3.9, user-flow P5 Task 8): one tool on one machine. A 1px rule above it; on its line the
 * mark, the tool's name in bold, what it is now in the tone's colour, and its buttons at the line's end; under it, its
 * detail boxes (an install's tail, a one-time code, a command to copy), indented to the name. Board 0.1: colour says
 * who acts (`needs` gold, `running` cyan with the mark's motion, `failed` red, `found` the green ✓ and muted words).
 * A phone puts the words and the buttons under the name, beside the mark.
 */

export type ToolLineTone = "found" | "needs" | "running" | "failed" | "off";

/** Each tone's mark and the word read in its place. */
const MARKS: Record<ToolLineTone, { mark: CheckMark; word: string }> = {
  found: { mark: "ok", word: "found" },
  needs: { mark: "warn", word: "needs you" },
  running: { mark: "run", word: "runs" },
  failed: { mark: "bad", word: "fails" },
  off: { mark: "off", word: "off" },
};

const item = recipe({ base: "flex min-w-0 flex-col gap-1.5 border-t border-edge py-1.5", variants: {}, defaults: {} });

/** The line: four columns on a desktop (the board's 22px, 170px, the rest, the buttons); two on a phone. */
const line = recipe({
  base: "grid items-center gap-x-2.5 gap-y-1 text-sm wide:grid-cols-[1rem_minmax(0,11rem)_minmax(0,1fr)_auto] max-wide:grid-cols-[1rem_minmax(0,1fr)] max-wide:[&>:nth-child(n+3)]:col-start-2",
  variants: {},
  defaults: {},
});

/** The running mark breathes (`state-fade`); with reduced motion it stands still and its sign says it. */
const markPlace = recipe({
  base: "inline-flex",
  variants: { motion: { still: "", running: "animate-state-fade motion-reduce:animate-none" } },
  defaults: { motion: "still" },
});

const name = recipe({ base: "min-w-0 font-semibold text-fg [overflow-wrap:anywhere]", variants: {}, defaults: {} });

/** What the tool is now: muted when nothing is asked, else in the colour of who acts. */
const state = recipe({
  base: "min-w-0 [overflow-wrap:break-word]",
  variants: { tone: { found: "text-fg-muted", needs: "text-attention", running: "text-progress", failed: "text-danger", off: "text-fg-muted" } },
  defaults: { tone: "found" },
});

const actions = recipe({ base: "flex flex-wrap items-center gap-2 wide:justify-end", variants: {}, defaults: {} });

/**
 * A detail box: the boards' `.draft`, indented to the name on a desktop; `mono` for output and commands, `row` for a code
 * with its buttons, `field` for a captioned field and its button, which lines up with the field (parity N5).
 */
const detail = recipe({
  base: "min-w-0 wide:ml-6.5",
  variants: { face: { mono: draftBox({ face: "mono" }), body: draftBox({ face: "body" }), row: `${draftBox({ face: "body" })} flex flex-wrap items-center gap-x-3.5 gap-y-2`, field: `${draftBox({ face: "body" })} flex flex-wrap items-end gap-x-3.5 gap-y-2` } },
  defaults: { face: "body" },
});

export type ToolLineProps = Omit<ComponentProps<"li">, "className" | "style"> & {
  tone: ToolLineTone;
  /** The tool's name, with its version once found ("Claude Code 2.1.316"). */
  name: string;
  /** What it is now ("signed in as @you", "not installed"); empty for nothing to say. */
  state: string;
  /** The buttons at the line's end. */
  actions?: ReactNode;
  /** `ToolLine.Detail`s under the line. */
  children?: ReactNode;
};

/** One tool row, an item of `ToolLine.List`. */
function ToolLineRoot({ tone, name: tool, state: now, actions: buttons, children, ...li }: ToolLineProps) {
  const { mark, word } = MARKS[tone];
  return (
    <li {...li} className={item()} data-tone={tone}>
      <div className={line()}>
        <span className={markPlace({ motion: tone === "running" ? "running" : "still" })}>
          <Mark mark={mark} word={word} />
        </span>
        <span className={name()}>{tool}</span>
        <span className={state({ tone })} data-part="tool-state">
          {now}
        </span>
        {buttons ? <span className={actions()}>{buttons}</span> : null}
      </div>
      {children}
    </li>
  );
}

const list = recipe({ base: "flex list-none flex-col p-0", variants: {}, defaults: {} });

function ToolLineList(props: Omit<ComponentProps<"ul">, "className" | "style">) {
  return <ul {...props} className={list()} />;
}

/** A detail's parts: its buttons at the box's end (`.End`), a command in the mono face (`.Command`), a field that takes the rest (`.Grow`). */
const end = recipe({ base: "ml-auto flex flex-wrap items-center gap-2", variants: {}, defaults: {} });
const command = recipe({ base: "min-w-0 font-mono text-xs [overflow-wrap:anywhere]", variants: {}, defaults: {} });
const grow = recipe({ base: "min-w-0 flex-1", variants: {}, defaults: {} });

function ToolLineEnd(props: Omit<ComponentProps<"span">, "className" | "style">) {
  return <span {...props} className={end()} />;
}

function ToolLineCommand(props: Omit<ComponentProps<"code">, "className" | "style">) {
  return <code {...props} className={command()} />;
}

function ToolLineGrow(props: Omit<ComponentProps<"span">, "className" | "style">) {
  return <span {...props} className={grow()} />;
}

export type ToolLineDetailProps = Omit<ComponentProps<"div">, "className" | "style"> & { face?: "mono" | "body" | "row" | "field" };

function ToolLineDetail({ face = "body", ...div }: ToolLineDetailProps) {
  return <div {...div} className={detail({ face })} />;
}

/** A machine's tool rows (`.List`), each a `ToolLine` with its `.Detail` boxes. */
export const ToolLine = Object.assign(ToolLineRoot, { List: ToolLineList, Detail: ToolLineDetail, End: ToolLineEnd, Command: ToolLineCommand, Grow: ToolLineGrow });
