import { useId, type ComponentProps, type ReactNode } from "react";
import { Label } from "./Label";
import { MonoChip } from "./MonoChip";
import { PathText } from "./PathText";
import { recipe } from "./recipe";

/**
 * Board 3.13's machine panel: a bordered panel on the page colour; `unknown` (a machine Jarvis cannot reach) on board
 * 0.1's MACHINE DOWN red-dim edge, dashed: what Jarvis made there is unknown, never absent.
 */
const machine = recipe({
  base: "flex min-w-0 flex-col gap-2.5 border bg-surface-page p-3 text-sm/[inherit] max-wide:text-sm",
  variants: { tone: { known: "border-edge", unknown: "border-dashed border-state-down-ring" } },
  defaults: { tone: "known" },
});

/** The head line: the name and its kind's chip, then its end (the room line, or the red line) at the right; on a phone the end wraps under. */
const HEAD = "flex min-w-0 flex-wrap items-center gap-x-2.5 gap-y-1";
const HEAD_END = "flex min-w-0 flex-wrap items-baseline gap-x-2.5 wide:ml-auto max-wide:basis-full";

/** The groups: one under the other on a phone, four abreast from the wide breakpoint (board 3.13). */
const GROUPS = "grid min-w-0 grid-cols-1 gap-x-5 gap-y-3 wide:grid-cols-4";

/** A ruled line of a group (board 3.13's row): a 1px rule above, its parts 8px apart. */
const RULED = "border-t border-edge pt-1";
/** It wraps: where a chip leaves the words under 8rem, the parts after the words go under them together, at the right. */
const ROW = "flex min-w-0 flex-wrap items-baseline gap-x-2";
/** The parts after the words (chip, size, aside, word): one unit at the line's end. */
const TAIL = "ml-auto flex flex-none items-baseline gap-2";
const MONO = "font-mono text-xs max-wide:text-sm/[inherit]";

/** The lead's widths: a worktree's name (48px) or "port 5173" and "pid 48211" (76px), so a group's words line up. */
const lead = recipe({ base: `flex-none ${MONO}`, variants: { width: { short: "w-12", wide: "w-19" } }, defaults: { width: "short" } });

/** The words: they wrap, never cut (a cut needs a touch path, `e2e/sweep.ts`); `mono` for a name a machine gave. */
const text = recipe({
  base: "min-w-0 flex-1 [overflow-wrap:anywhere]",
  // `room`: a line with a chip keeps 8rem for its words, else the chip and size go under; `fill` takes what is left.
  variants: { face: { body: "", mono: MONO }, basis: { fill: "basis-0", room: "basis-32" } },
  defaults: { face: "body", basis: "fill" },
});

/** A state word at the line's end: board 3.13's `.lbl`, cyan while working (`.lbl.cy`), board 0.1's held word for MODEL PLACE. */
const word = recipe({
  base: "flex-none font-mono text-xs tracking-widest uppercase max-wide:text-sm/[inherit]",
  variants: { tone: { working: "text-state-working", held: "text-state-held-word", idle: "text-state-idle" } },
  defaults: { tone: "idle" },
});

/** A muted line: a group's empty word and its note (board 0.1's `.ev`), a folder, a leftover's detail. */
const quiet = recipe({ base: "text-xs text-fg-muted max-wide:text-sm/[inherit]", variants: { ruled: { yes: RULED, no: "" } }, defaults: { ruled: "no" } });

type MachineProps = Omit<ComponentProps<"section">, "className" | "style"> & {
  /** `known`: the sweep read it; `unknown`: Jarvis cannot reach it. */
  tone: "known" | "unknown";
  /** Its name, which names the region. */
  "aria-label": string;
};

/** One machine's panel, a list item of `ResourceList`. */
function ResourceMachine({ tone, ...section }: MachineProps) {
  return (
    <li className="min-w-0">
      <section {...section} className={machine({ tone })} />
    </li>
  );
}

type HeadProps = {
  /** The machine's name, bold. */
  name: string;
  /** Its kind's chip (Local, SSH, WSL); none for a machine no longer listed. */
  platform: string | null;
  /** At the line's end: the room line, or "Jarvis cannot reach this machine". */
  children?: ReactNode;
};

/** The machine's head line. */
function ResourceHead({ name, platform, children }: HeadProps) {
  return (
    <div className={HEAD}>
      <span className="font-semibold" data-part="machine-name">
        {name}
      </span>
      {platform === null ? null : <MonoChip.Tag data-part="platform">{platform}</MonoChip.Tag>}
      {children === undefined ? null : <div className={HEAD_END}>{children}</div>}
    </div>
  );
}

type RoomProps = {
  disk: string;
  memory: string | null;
  /** The part under its floor: red. */
  low: "disk" | "memory" | null;
};

/** Boards 3.9 and 3.13's room line: "ROOM 120 GB free · 9.1 GB memory free", the part under a floor red. */
function ResourceRoom({ disk, memory, low }: RoomProps) {
  const part = (words: string, which: "disk" | "memory") => (
    <span data-part={`room-${which}`} className={low === which ? "text-danger" : undefined}>
      {words}
    </span>
  );
  return (
    <span className="flex min-w-0 flex-wrap items-baseline gap-x-2.5" data-part="room">
      <Label>Room</Label>
      <span>
        {part(disk, "disk")}
        {memory === null ? null : (
          <>
            {" · "}
            {part(memory, "memory")}
          </>
        )}
      </span>
    </span>
  );
}

/** Board 3.13's red line on a machine Jarvis cannot reach (board 0.1's MACHINE DOWN red). */
function ResourceUnreachable(props: Omit<ComponentProps<"span">, "className" | "style">) {
  return <span {...props} className="text-danger" />;
}

/** A muted line of the machine: why new work waits there, what an unknown machine means. */
function ResourceNote(props: Omit<ComponentProps<"p">, "className" | "style">) {
  return <p {...props} className={quiet()} />;
}

/** The machine's groups side by side (board 3.13: four abreast, one under the other on a phone). */
function ResourceGroups(props: Omit<ComponentProps<"div">, "className" | "style">) {
  return <div {...props} className={GROUPS} />;
}

type GroupProps = {
  /** Its caption: "Sessions · 2". */
  label: string;
  /** What it says with no line: "None". */
  empty: string;
  /** A muted line under its lines. */
  note?: string | null;
  /** Its `ResourceList.Line`s; none shows `empty`. */
  children: ReactNode[];
  [data: `data-${string}`]: string | undefined;
};

/** One group of a machine: its caption over its ruled lines, or its empty word on a rule. */
function ResourceGroup({ label, empty, note = null, children, ...data }: GroupProps) {
  const captionId = useId();
  return (
    <div {...data} className="flex min-w-0 flex-col gap-1">
      <Label id={captionId} data-part="group-label">
        {label}
      </Label>
      {children.length === 0 ? (
        <p className={quiet({ ruled: "yes" })} data-part="group-empty">
          {empty}
        </p>
      ) : (
        <ul aria-labelledby={captionId} className="flex min-w-0 flex-col gap-1">
          {children}
        </ul>
      )}
      {note === null ? null : (
        <p className={quiet()} data-part="group-note">
          {note}
        </p>
      )}
    </div>
  );
}

export type ResourceLineProps = {
  /** Mono, before the words, at `leadWidth`. */
  lead?: string;
  leadWidth?: "short" | "wide";
  text: string;
  face?: "mono";
  /** Mono, right after the words. */
  name?: string;
  /** A muted chip after the words: "kept · 16 days". */
  chip?: string;
  /** Its size, mono. */
  size?: string;
  /** Muted, at the line's end. */
  aside?: string;
  /** A state word at the line's end. */
  word?: { text: string; tone: "working" | "held" | "idle" };
  /** A folder under the line. */
  path?: string;
  /** A muted line under it. */
  detail?: string;
  [data: `data-${string}`]: string | undefined;
};

/** One ruled line of a group (board 3.13): its parts on one line that wraps, then its folder and detail under it. */
function ResourceLine({ lead: leadText, leadWidth = "short", text: words, face, name, chip, size, aside, word: state, path, detail, ...data }: ResourceLineProps) {
  return (
    <li {...data} className={`flex min-w-0 flex-col gap-px ${RULED}`}>
      <div className={ROW}>
        {leadText === undefined ? null : (
          <span className={lead({ width: leadWidth })} data-part="lead">
            {leadText}
          </span>
        )}
        <span className={text({ face: face ?? "body", basis: chip === undefined ? "fill" : "room" })} data-part="text">
          {words}
          {name === undefined ? null : (
            <>
              {" "}
              <span className={MONO} data-part="name">
                {name}
              </span>
            </>
          )}
        </span>
        {chip === undefined && size === undefined && aside === undefined && state === undefined ? null : (
          <span className={TAIL}>
            {chip === undefined ? null : <MonoChip.Tag data-part="chip">{chip}</MonoChip.Tag>}
            {size === undefined ? null : (
              <span className={`flex-none ${MONO}`} data-part="size">
                {size}
              </span>
            )}
            {aside === undefined ? null : (
              <span className="flex-none text-fg-muted" data-part="aside">
                {aside}
              </span>
            )}
            {state === undefined ? null : (
              <span className={word({ tone: state.tone })} data-part="word">
                {state.text}
              </span>
            )}
          </span>
        )}
      </div>
      {path === undefined ? null : (
        <span className={quiet()} data-part="path">
          <PathText>{path}</PathText>
        </span>
      )}
      {detail === undefined ? null : (
        <span className={quiet()} data-part="detail">
          {detail}
        </span>
      )}
    </li>
  );
}

/** The machines, one panel each, one under the other. */
function ResourceListRoot(props: Omit<ComponentProps<"ul">, "className" | "style">) {
  return <ul {...props} className="grid min-w-0 gap-3" />;
}

/**
 * Board 3.13's resource panel (bounded resources, Task 14): a list of machines (`ResourceList.Machine`), each with its
 * head (`.Head`, with `.Room` or `.Unreachable` at its end), its notes (`.Note`), and its groups (`.Groups` of `.Group`,
 * each of `.Line`s). It reports only: it holds no control.
 */
export const ResourceList = Object.assign(ResourceListRoot, {
  Machine: ResourceMachine,
  Head: ResourceHead,
  Room: ResourceRoom,
  Unreachable: ResourceUnreachable,
  Note: ResourceNote,
  Groups: ResourceGroups,
  Group: ResourceGroup,
  Line: ResourceLine,
});
