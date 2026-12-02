import { createContext, use, useId, type ComponentProps, type ReactNode } from "react";
import { Button } from "./Button";
import { FOCUS_RING_INSET } from "./focusRing";
import { Help, HELP_LINE } from "./Help";
import { PRESSED } from "./pressed";
import { recipe } from "./recipe";

/**
 * The row: 64px at least over its bottom edge, tinted gold while staged. A control row wraps, so a
 * control too wide for the text's line goes under it; `place="under"` always puts it there, and
 * `place="fill"` lays the row on its card's columns (`Grid`, issue #5). A control row
 * its caller makes focusable (`tabIndex={-1}`: Changed and Search move the focus to it) shows the
 * inset ring. A row a link just landed on (`landed`) has the accent's inset edge, a static mark.
 */
const row = recipe({
  base: "min-h-16 border-b border-edge",
  variants: {
    kind: {
      control: `flex flex-wrap gap-x-4 gap-y-2 px-3 py-2.5 ${FOCUS_RING_INSET}`,
      // A `fill` row (issue #5): on its card's columns where the card is wide (`Grid`), the words, the field, a line's
      // action, the chip and Reset; on a narrow card its own two, the words over the field, the chip and Reset under it.
      fill: `grid grid-cols-[minmax(0,1fr)_auto] gap-x-4 gap-y-2 px-3 py-2.5 @3xl:grid-cols-subgrid @3xl:gap-x-0 ${FOCUS_RING_INSET}`,
      // On the phone Use default goes under the link, away from its arrow.
      link: "flex max-wide:flex-col",
    },
    // A control row's parts sit in the line's middle; a `fill` row's on one baseline, so the name, the field's first
    // line of text, the chip, Reset and a line's Remove read as one line beside a tall control (issue #5). A link stretches.
    align: {
      center: "items-center",
      baseline: "items-baseline",
      stretch: "items-stretch",
    },
    tone: {
      default: "",
      set: "",
      staged: "bg-attention-tint",
    },
    landed: {
      yes: "outline-2 -outline-offset-2 outline-accent",
      no: "",
    },
  },
  defaults: { kind: "control", tone: "default", landed: "no", align: "center" },
});

/**
 * The words: the crumb, the label and the mark; they take the line, down to 12rem, before the control wraps. In a
 * `fill` row they are its first column (12rem on a wide card, so the controls of a card's rows start on one line), or
 * its first line on a narrow one.
 */
const words = recipe({
  base: "flex min-w-0 flex-col gap-0.5",
  variants: {
    place: { end: "grow basis-48", under: "grow basis-48", fill: "col-span-full row-start-1 @3xl:col-span-1 @3xl:col-start-1 @3xl:pr-4" },
    // An aside at the name (D17 U6 A): on the phone the words lead and the aside follows them on their line.
    lead: { yes: "max-wide:order-first", no: "" },
  },
  defaults: { place: "end", lead: "no" },
});

const crumb = recipe({ base: "font-mono text-xs text-fg-muted", variants: {}, defaults: {} });

const label = recipe({ base: "min-w-0 text-sm leading-normal font-semibold text-fg", variants: {}, defaults: {} });

/** The label's line with its help's ? after it (issue #6). */
const labelLine = recipe({ base: HELP_LINE, variants: {}, defaults: {} });

/** The mark line: mono 12px, muted for a default, the accent for a value set here, gold while staged. */
const mark = recipe({
  base: "font-mono text-xs",
  variants: {
    tone: {
      default: "text-fg-muted",
      set: "text-accent",
      staged: "text-attention",
    },
    // A control row's mark is a word of its own (DEFAULT, SET HERE, STAGED), in capitals as the leads name it; a link row's is the setting's value, as written.
    kind: { control: "tracking-wider uppercase", link: "" },
  },
  defaults: { tone: "default", kind: "control" },
});

/**
 * The control's slot: at the end of the text's line, the row's width under it (`under`); a field's error goes under the
 * field. In a `fill` row it is the field's column and a line's action's (`Line`): beside the words on a wide card, under
 * them on a narrow one, its parts in the field's column (so every field of a card ends on one edge) but a list's `Lines`.
 */
const slot = recipe({
  base: "min-w-0 max-w-full",
  variants: {
    place: {
      end: "flex shrink-0 flex-col items-end gap-1",
      under: "flex basis-full flex-col items-stretch gap-1",
      fill: "col-span-full row-start-2 grid grid-cols-[minmax(0,1fr)_auto] gap-x-0 gap-y-1 [&>*]:col-start-1 @3xl:col-span-2 @3xl:col-start-2 @3xl:row-start-1 @3xl:grid-cols-subgrid @3xl:gap-x-0",
    },
  },
  defaults: { place: "end" },
});

/**
 * A row's chip at the line's end, after its control (a Setup row's source, board P1-T-B); `name`: on the phone it moves
 * to the right of the row's name, the control on the line under them (board 5.16's usage rules, D17 U6 A). In a `fill`
 * row it is the card's chip column, as wide as the card's widest chip, so no chip narrows a field; on a narrow card it
 * starts the line under the field.
 */
const aside = recipe({
  base: "flex shrink-0 items-center",
  variants: { at: { end: "", name: "max-wide:-order-1", head: "", fill: "col-start-1 row-start-3 justify-self-start @3xl:col-start-4 @3xl:row-start-1 @3xl:pl-4" } },
  defaults: { at: "end" },
});

/** A `fill` row's Reset: the card's last column, after the chip; on a narrow card at the end of the chip's line. */
const back = recipe({ base: "col-start-2 row-start-3 flex justify-self-end @3xl:col-start-5 @3xl:row-start-1 @3xl:pl-4", variants: {}, defaults: {} });

/**
 * A card of setting rows (`Grid`): one column on a narrow card, five on a wide one that its `fill` rows share
 * (`subgrid`): the words' 12rem with the row's inset and the space after them, the fields, a line's action, the chips and
 * Reset, each part after the field 16px from the one before it, so a column no row fills takes no room. Each part but a
 * `fill` row takes the card's width. The card is the width container its rows ask (`@3xl`, 48rem). From the container's
 * 7xl (80rem: an ultra-wide window's Settings, issue #60) its rows sit two a line, each on five columns of its own, so
 * no field runs the width of the window; a part that is no row (a note, a link) still takes the whole width.
 */
const card = recipe({ base: "@container min-w-0", variants: {}, defaults: {} });
const cardColumns = recipe({
  base: "grid min-w-0 grid-cols-1 [&>*]:col-span-full @3xl:grid-cols-[--spacing(55)_minmax(0,1fr)_auto_auto_auto] @7xl:grid-cols-[repeat(2,--spacing(55)_minmax(0,1fr)_auto_auto_auto)] @7xl:[&>[role=group]]:col-span-5",
  variants: {},
  defaults: {},
});

/** The lines of a list in a `fill` row's slot (`Lines`), each a `Line` on the slot's two columns. */
const lines = recipe({ base: "col-span-full grid min-w-0 grid-cols-subgrid gap-y-1 [&>*]:col-span-full", variants: {}, defaults: {} });
const line = recipe({ base: "col-span-full grid min-w-0 grid-cols-subgrid items-baseline", variants: {}, defaults: {} });
const lineField = recipe({ base: "col-start-1 flex min-w-0 flex-col", variants: {}, defaults: {} });
const lineAction = recipe({ base: "col-start-2 flex pl-2 @3xl:pl-4", variants: {}, defaults: {} });

/** A link row's words and arrow: one button the row's height, pressing to the tint; its edge, clear at rest, shows the press. */
const link = recipe({
  base: `flex min-h-16 min-w-0 flex-1 cursor-pointer items-center gap-3 border border-transparent bg-transparent px-3 py-2.5 text-left hover:bg-accent-tint ${PRESSED.tint} ${FOCUS_RING_INSET}`,
  // On the phone Use default follows under it: no gap of padding between the two.
  variants: { foot: { action: "max-wide:pb-0", none: "" } },
  defaults: { foot: "none" },
});

/** A link row's Use default: beside the link, under it at its end on the phone. */
const defaultSlot = recipe({ base: "flex shrink-0 items-center px-3 max-wide:justify-end", variants: {}, defaults: {} });

/** A control row's hint: muted lines the row's width, under its control. */
const hintLook = recipe({ base: "col-span-full flex basis-full flex-col gap-1 font-body text-sm text-fg-muted", variants: {}, defaults: {} });

const arrow = recipe({ base: "ml-auto font-mono text-fg-muted", variants: {}, defaults: {} });

type Tone = "default" | "set" | "staged";

/** What the row's way back says and does: Use default (`use-default`), or Reset, back one layer (`reset`, spec §7). */
const BACK = {
  default: { words: "Use default", action: "use-default", name: (label: string) => `Use default for ${label}` },
  layer: { words: "Reset", action: "reset", name: (label: string) => `Reset ${label}` },
} as const;

type SettingRowShared = Omit<ComponentProps<"div">, "className" | "style" | "children" | "role"> & {
  /** The setting's name, which names the row's group. */
  label: string;
  /** The line under the label: DEFAULT, SET HERE, STAGED · was <old> (its words the caller's, `[data-source-of]` too). */
  mark: ReactNode;
  /** `default` muted, `set` the accent, `staged` gold with the row tinted (`data-part="staged-mark"`). */
  tone: Tone;
  /** Where the setting lives, over the label ("REPOSITORIES › acme/demo"); none by default. */
  crumb?: string;
  /** Use default: shown only when given (a value set here, or staged). */
  onUseDefault?(): void;
  /** Its words: `default`, Use default; `layer`, Reset (a Setup row goes back one layer). `default` by default. */
  back?: keyof typeof BACK;
};

export type SettingRowProps =
  /** A setting and its control (a section's row). */
  | (SettingRowShared & {
      children: ReactNode;
      /** Where the control goes: `end` of the text's line (default), `under` it at the row's width (a wide control), or `fill` the rest of the line. */
      place?: "end" | "under" | "fill";
      /** What follows the control at the line's end (a Setup row's source chip); none by default. */
      aside?: ReactNode;
      /**
       * Where the aside goes: the line's end (`end`, default); right of the name on the phone, the control under (`name`);
       * or on the head's line before a control placed `under` it (`head`: the Machines tab's Tie, user-flow P5 Task 9).
       */
      asideAt?: "end" | "name" | "head";
      /** A Changed or Search link just opened this row: the accent's inset edge and `data-landed` (a mouse press shows no focus ring). */
      landed?: boolean;
      /** Muted lines about this setting ("4 used", what a choice does), inside the row under its control; none by default. */
      hint?: ReactNode;
      /**
       * What the setting does, when Jarvis uses it, and an example (issue #6): a ? after the label ("Help: <label>")
       * shows it at once in a popover (`Help`, issue #61); none by default.
       */
      help?: string;
      onOpen?: never;
    })
  /** A link to the setting's own row (Changed and Search, Ruling SP-8): no control here. */
  | (SettingRowShared & { onOpen(): void; children?: never; place?: never; aside?: never; asideAt?: never; landed?: never; hint?: never; help?: never });

function Words({
  label: name,
  mark: line,
  tone,
  crumb: where,
  labelId,
  kind,
  place = "end",
  lead = false,
  help = null,
}: Pick<SettingRowShared, "label" | "mark" | "tone" | "crumb"> & { labelId?: string; kind: "control" | "link"; place?: "end" | "under" | "fill"; lead?: boolean; help?: ReactNode }) {
  const named = (
    <span id={labelId} data-part="label" className={label()}>
      {name}
    </span>
  );
  return (
    <span className={words({ place, lead: lead ? "yes" : "no" })}>
      {where === undefined ? null : (
        <span data-part="crumb" className={crumb()}>
          {where}
        </span>
      )}
      {help === null ? (
        named
      ) : (
        <span className={labelLine()}>
          {named}
          {help}
        </span>
      )}
      <span data-part={tone === "staged" ? "staged-mark" : "mark"} className={mark({ tone, kind })}>
        {line}
      </span>
    </span>
  );
}

/**
 * One setting in a section, or a link to it. A control row is a `group` named by its label: on the
 * left an optional crumb, the label and the mark line; on the right Use default
 * (`data-action="use-default"`, "Use default for <label>") and the control the caller gives.
 * With `onOpen` and no control, the crumb, label, mark and an arrow are one button, Use default a
 * button beside it.
 */
function SettingRowRoot(props: SettingRowProps) {
  // A `fill` row lays out on its card's columns: alone, it is a card of one row.
  const inCard = use(InCard);
  return props.onOpen === undefined && props.place === "fill" && !inCard ? (
    <Grid>
      <Row {...props} />
    </Grid>
  ) : (
    <Row {...props} />
  );
}

function Row({ label: name, mark: line, tone, crumb: where, onUseDefault, back: backTo = "default", onOpen, place = "end", aside: after, asideAt = "end", landed = false, hint, help: helpWords, children, ...div }: SettingRowProps) {
  const labelId = useId();
  // The ? after the label (issue #6), its words in a popover (`Help`, issue #61); none without words.
  const help = helpWords === undefined || helpWords === "" ? null : <Help about={name} words={helpWords} />;
  const way = BACK[backTo];
  const useDefault =
    onUseDefault === undefined ? null : (
      <Button variant="link" aria-label={way.name(name)} data-action={way.action} onClick={onUseDefault}>
        {way.words}
      </Button>
    );
  if (onOpen !== undefined) {
    return (
      <div {...div} className={row({ kind: "link", tone, align: "stretch" })}>
        <button type="button" className={link({ foot: useDefault === null ? "none" : "action" })} onClick={onOpen}>
          <Words label={name} mark={line} tone={tone} crumb={where} kind="link" />
          <span data-part="arrow" aria-hidden="true" className={arrow()}>
            {">"}
          </span>
        </button>
        {useDefault === null ? null : <span className={defaultSlot()}>{useDefault}</span>}
      </div>
    );
  }
  const hasAside = after !== undefined && after !== null;
  if (place === "fill") {
    // The card's columns: the words, the control (a field and a line's action), the chip and Reset (issue #5).
    return (
      <div role="group" aria-labelledby={labelId} {...div} data-landed={landed ? "" : undefined} className={row({ kind: "fill", tone, landed: landed ? "yes" : "no", align: "baseline" })}>
        <Words label={name} mark={line} tone={tone} crumb={where} labelId={labelId} kind="control" place={place} help={help} />
        <div data-part="control" className={slot({ place })}>
          {children}
        </div>
        {hasAside ? (
          <div data-part="aside" className={aside({ at: "fill" })}>
            {after}
          </div>
        ) : null}
        {useDefault === null ? null : <span className={back()}>{useDefault}</span>}
        {hint === undefined || hint === null ? null : (
          <div data-part="hint" className={hintLook()}>
            {hint}
          </div>
        )}
      </div>
    );
  }
  return (
    <div role="group" aria-labelledby={labelId} {...div} data-landed={landed ? "" : undefined} className={row({ kind: "control", tone, landed: landed ? "yes" : "no", align: "center" })}>
      <Words label={name} mark={line} tone={tone} crumb={where} labelId={labelId} kind="control" place={place} lead={asideAt === "name" && hasAside} help={help} />
      {useDefault}
      {asideAt !== "head" || !hasAside ? null : (
        <div data-part="aside" className={aside({ at: asideAt })}>
          {after}
        </div>
      )}
      <div data-part="control" className={slot({ place })}>
        {children}
      </div>
      {asideAt === "head" || !hasAside ? null : (
        <div data-part="aside" className={aside({ at: asideAt })}>
          {after}
        </div>
      )}
      {hint === undefined || hint === null ? null : (
        <div data-part="hint" className={hintLook()}>
          {hint}
        </div>
      )}
    </div>
  );
}

/** Whether a row is inside a card (`Grid`): a `fill` row alone makes its own. */
const InCard = createContext(false);

/**
 * A card of setting rows (issue #5): its `fill` rows share its columns, so the words of every row start their fields on
 * one line and every field ends on one edge, however wide a row's chip, with or without Reset or a line's action. Any
 * other part (a note, a link, a row of another place) takes the card's width. On a card narrower than 48rem each
 * `fill` row stacks its words, its control, and its chip and Reset.
 */
function Grid({ children, ...div }: Omit<ComponentProps<"div">, "className" | "style">) {
  return (
    <div className={card()}>
      <div {...div} className={cardColumns()}>
        <InCard value>{children}</InCard>
      </div>
    </div>
  );
}

/** A list's lines in a `fill` row's control (a Setup row's checks): each a `Line`, any other part the slot's width. */
function Lines(div: Omit<ComponentProps<"div">, "className" | "style">) {
  return <div {...div} className={lines()} />;
}

/**
 * One line of a list in a `fill` row: its field, then its `action` (Remove) in the card's action column, on the field's
 * baseline, so its field ends where a field with no action does.
 */
function Line({ action, children, ...div }: Omit<ComponentProps<"div">, "className" | "style"> & { action: ReactNode }) {
  return (
    <div {...div} className={line()}>
      <div className={lineField()}>{children}</div>
      <div className={lineAction()}>{action}</div>
    </div>
  );
}

export const SettingRow = Object.assign(SettingRowRoot, { Grid, Lines, Line });
