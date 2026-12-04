import { createContext, use, useId, type ComponentProps, type ReactNode } from "react";
import { recipe } from "./recipe";
import { TextLink } from "./TextLink";

/*
 * Board 6.3's report: a pane on the panel colour (`.pane`), edged in the success colour, 16px by 18px in (14px on a
 * phone), its parts 10px apart.
 */
const report = recipe({
  base: "flex flex-col gap-2.5 border border-success bg-surface-panel px-4.5 py-4 text-sm max-wide:p-3.5",
  variants: {},
  defaults: {},
});

/** The head's title (`.o.gr`, 16px Orbitron, wide spacing) in the success colour, which names the report. */
const title = recipe({ base: "m-0 min-w-0 grow font-display text-base font-medium tracking-wider text-success [overflow-wrap:anywhere]", variants: {}, defaults: {} });

/** A count's number (`.o`, 24px Orbitron) in its tone. */
const number = recipe({
  base: "m-0 font-display text-2xl leading-none",
  variants: { tone: { success: "text-success", idle: "text-fg-muted", danger: "text-danger" } },
  defaults: { tone: "idle" },
});

/** A mono caption (`.lbl`). */
const CAPTION = "font-mono text-xs tracking-widest text-fg-muted uppercase";

/** A line of words in its tone: what was left behind, or that there was nothing to do (`idle`, muted). */
const note = recipe({
  base: "m-0 text-sm",
  variants: { tone: { success: "text-success", attention: "text-attention", danger: "text-danger", idle: "text-fg-muted" } },
  defaults: { tone: "success" },
});

const ReportContext = createContext<{ titleId: string } | null>(null);

export type ReportProps = Omit<ComponentProps<"section">, "className" | "style" | "aria-labelledby">;

/** The report, a region named by its `Report.Head`'s title. */
function ReportRoot({ children, ...section }: ReportProps) {
  const titleId = useId();
  return (
    <ReportContext value={{ titleId }}>
      <section {...section} aria-labelledby={titleId} className={report()}>
        {children}
      </section>
    </ReportContext>
  );
}

/** The head line: the title (`BATCH epic #40 · DONE`), which names the report, and how long it took at the line's end. */
function ReportHead({ title: words, time }: { title: string; time: string }) {
  const context = use(ReportContext);
  return (
    <div className="flex flex-wrap items-baseline gap-x-4 gap-y-1">
      <h2 className={title()} id={context?.titleId}>
        {words}
      </h2>
      <span className={CAPTION} data-part="took">
        {time}
      </span>
    </div>
  );
}

/** The counts side by side, 34px apart (24px on a phone). */
function ReportTallies({ children }: { children: ReactNode }) {
  return (
    <dl className="m-0 flex flex-wrap gap-x-8.5 gap-y-2 max-wide:gap-x-6">
      {children}
    </dl>
  );
}

/** One count: its number in its tone over its word (`merged`, `skipped`, `blocked`). */
function ReportTally({ count, word, tone }: { count: number; word: string; tone: "success" | "idle" | "danger" }) {
  return (
    <div className="flex flex-col-reverse gap-0.5" data-tally={word}>
      <dt className={CAPTION}>{word}</dt>
      <dd className={number({ tone })}>{count}</dd>
    </div>
  );
}

/** The Items' rows, each under a 1px rule. */
function ReportRows({ label, id, hidden, children }: { label: string; id?: string; hidden?: boolean; children: ReactNode }) {
  return (
    <ul aria-label={label} id={id} hidden={hidden} className="m-0 flex list-none flex-col p-0">
      {children}
    </ul>
  );
}

export type ReportRowProps = Omit<ComponentProps<"li">, "className" | "style" | "children"> & {
  /** The Item's number, `#102`. */
  name: string;
  /** Its title, taking the room left. */
  title: string;
  /** Its PR's link, or a dash (`—`) without one. */
  link: ReactNode;
  /** What it came to (`MonoChip.Outcome`). */
  outcome: ReactNode;
  /** Below the line, a blocked Item's reason and its Retry (board 6.3's FAILS). */
  children?: ReactNode;
};

/** One Item: its number (42px), its title (the room left, wrapping), its PR (70px) and what it came to (72px), anything more below. */
function ReportRow({ name, title: words, link, outcome, children, ...li }: ReportRowProps) {
  return (
    <li {...li} className="flex flex-col gap-1.5 border-t border-edge py-1 text-xs/[normal] wide:text-sm/[normal]">
      <div className="grid grid-cols-[--spacing(10.5)_minmax(0,1fr)_--spacing(17.5)_--spacing(18)] items-center gap-x-2.5">
        <span className="font-mono tracking-widest text-fg">{name}</span>
        <span className="min-w-0 [overflow-wrap:anywhere]">{words}</span>
        <span className="font-mono">{link}</span>
        <span className="flex justify-center">{outcome}</span>
      </div>
      {children}
    </li>
  );
}

export type ReportHandProps = Omit<ComponentProps<"li">, "className" | "style" | "children"> & {
  /** The Item's number, `#102`. */
  name: string;
  /** What a person did by hand, taking the room left. */
  what: string;
  /** When, a mono caption. */
  when: string;
  /** Its action (Copy as RCA row). */
  action: ReactNode;
};

/**
 * One step a person did outside the flow (issue #154), a row of the "Done by hand" list: the Item's number (42px, as the
 * Items' rows), what was done, when (a muted mono caption) and its action, which wraps below on a phone. Not on board 6.3.
 */
function ReportHand({ name, what, when, action, ...li }: ReportHandProps) {
  return (
    <li {...li} className="flex flex-wrap items-center gap-x-2.5 gap-y-1 border-t border-edge py-1 text-xs/[normal] wide:text-sm/[normal]">
      <span className="w-10.5 shrink-0 font-mono tracking-widest text-fg">{name}</span>
      <span className="min-w-0 grow basis-40 [overflow-wrap:anywhere]">{what}</span>
      <span className="font-mono text-fg-muted" data-part="when">
        {when}
      </span>
      {action}
    </li>
  );
}

/** Under a blocked Item's line (board 6.3's FAILS): why, in red, taking the room left, and its action (a Retry). */
function ReportReason({ children, action }: { children: ReactNode; action: ReactNode }) {
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
      <p className="m-0 min-w-0 grow text-danger" data-part="reason">
        {children}
      </p>
      {action}
    </div>
  );
}

/**
 * Under the line of an Item done without a PR (issue #90): why it needed no code, muted, then each write its Worker
 * reported, a URL as a link (an issue it filed), any other words as they are.
 */
function ReportWrites({ why, writes }: { why: string | null; writes: readonly string[] }) {
  return (
    <div className="flex flex-col gap-1 text-fg-muted" data-part="writes">
      {why === null ? null : <p className="m-0 [overflow-wrap:anywhere]">{why}</p>}
      {writes.length === 0 ? null : (
        <ul aria-label="What it wrote" className="m-0 flex list-none flex-col gap-0.5 p-0 font-mono">
          {writes.map((write) => (
            <li key={write} className="min-w-0 [overflow-wrap:anywhere]">
              {/^https?:\/\//.test(write) ? <TextLink href={write}>{write}</TextLink> : write}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

const cell = recipe({
  base: "m-0 font-mono",
  variants: { limit: { within: "text-fg-muted", above: "text-danger" } },
  defaults: { limit: "within" },
});

/**
 * Under an Item's line (issue #107): the cell its Worker ran on, "ran on sonnet, high", muted; red with "above the
 * limit" after it when its session ran above the ceiling.
 */
function ReportCell({ ranOn, limit }: { ranOn: string; limit: "within" | "above" }) {
  return (
    <p className={cell({ limit })} data-part="ran-on" data-limit={limit}>
      ran on {ranOn}
      {limit === "above" ? " · above the limit" : null}
    </p>
  );
}

/** Under an Item's line (issue #96): its agent sessions' tokens and each step's, muted, on the cell's mono line. */
function ReportTokens({ children }: { children: ReactNode }) {
  return (
    <p className={cell()} data-part="tokens">
      {children}
    </p>
  );
}

/** A line of the report in its tone: what was left behind, or that there was nothing to do. */
function ReportNote({ tone, children, ...p }: Omit<ComponentProps<"p">, "className" | "style"> & { tone: "success" | "attention" | "danger" | "idle" }) {
  return (
    <p {...p} className={note({ tone })}>
      {children}
    </p>
  );
}

/** The buttons at the report's end (Copy as text, Close the batch), right-aligned; two equal columns on a phone. */
function ReportActions(props: Omit<ComponentProps<"div">, "className" | "style">) {
  return <div {...props} className="flex flex-wrap items-center justify-end gap-2 max-wide:grid max-wide:grid-cols-2" />;
}

/**
 * Board 6.3's batch report (D9): `Report.Head`, `.Tallies` and `.Tally`, the facts (a `FactList`), `.Rows` and `.Row`
 * (a blocked Item's `.Reason` under it, an Item done without a PR's `.Writes`, its `.Cell` and `.Tokens`), `.Hand` (a row of the
 * "Done by hand" list, issue #154), `.Note`, `.Actions`.
 */
export const Report = Object.assign(ReportRoot, {
  Head: ReportHead,
  Tallies: ReportTallies,
  Tally: ReportTally,
  Rows: ReportRows,
  Row: ReportRow,
  Hand: ReportHand,
  Reason: ReportReason,
  Writes: ReportWrites,
  Cell: ReportCell,
  Tokens: ReportTokens,
  Note: ReportNote,
  Actions: ReportActions,
});
