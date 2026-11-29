import { useId, type ComponentProps, type ReactNode } from "react";
import { Button } from "./Button";
import { FOCUS_RING_INSET } from "./focusRing";
import { PRESSED } from "./pressed";
import { recipe } from "./recipe";

/**
 * The row: 64px at least over its bottom edge, tinted gold while staged. A control row wraps, so a
 * control too wide for the text's line goes under it; `place="under"` always puts it there, and
 * `place="fill"` lets it take the rest of the text's line (a Setup row's field, board P1-T-B), its words, chip and
 * Reset at the row's top. A control row
 * its caller makes focusable (`tabIndex={-1}`: Changed and Search move the focus to it) shows the
 * inset ring. A row a link just landed on (`landed`) has the accent's inset edge, a static mark.
 */
const row = recipe({
  base: "min-h-16 border-b border-edge",
  variants: {
    kind: {
      control: `flex flex-wrap gap-x-4 gap-y-2 px-3 py-2.5 ${FOCUS_RING_INSET}`,
      // On the phone Use default goes under the link, away from its arrow.
      link: "flex max-wide:flex-col",
    },
    // A control row's parts sit in the line's middle; beside a `fill` control at its top, level with the control's
    // first line (board P1-T-B's `.srow`), so a tall control does not push its name and chip down. A link stretches.
    align: {
      center: "items-center",
      top: "items-start",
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
 * The words: the crumb, the label and the mark; they take the line, down to 12rem, before the control wraps. Beside a
 * `fill` control they keep 12rem, so the controls of a section's rows start on one line.
 */
const words = recipe({
  base: "flex min-w-0 basis-48 flex-col gap-0.5",
  variants: {
    place: { end: "grow", under: "grow", fill: "grow-0" },
    // An aside at the name (D17 U6 A): on the phone the words lead and the aside follows them on their line.
    lead: { yes: "max-wide:order-first", no: "" },
  },
  defaults: { place: "end", lead: "no" },
});

const crumb = recipe({ base: "font-mono text-xs text-fg-muted", variants: {}, defaults: {} });

const label = recipe({ base: "text-sm leading-normal font-semibold text-fg", variants: {}, defaults: {} });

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
 * The control's slot: at the end of the text's line, the row's width under it (`under`), or the rest of the text's
 * line, three parts to the words' one, down to 20rem before it wraps under them (`fill`); a field's error goes under the field.
 */
const slot = recipe({
  base: "flex min-w-0 max-w-full flex-col gap-1",
  variants: { place: { end: "shrink-0 items-end", under: "basis-full items-stretch", fill: "grow-3 basis-80 items-stretch" } },
  defaults: { place: "end" },
});

/**
 * A row's chip at the line's end, after its control (a Setup row's source, board P1-T-B); `name`: on the phone it moves
 * to the right of the row's name, the control on the line under them (board 5.16's usage rules, D17 U6 A).
 */
const aside = recipe({ base: "flex shrink-0 items-center", variants: { at: { end: "", name: "max-wide:-order-1", head: "" } }, defaults: { at: "end" } });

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
const hintLook = recipe({ base: "flex basis-full flex-col gap-1 font-body text-sm text-fg-muted", variants: {}, defaults: {} });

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
      onOpen?: never;
    })
  /** A link to the setting's own row (Changed and Search, Ruling SP-8): no control here. */
  | (SettingRowShared & { onOpen(): void; children?: never; place?: never; aside?: never; asideAt?: never; landed?: never; hint?: never });

function Words({
  label: name,
  mark: line,
  tone,
  crumb: where,
  labelId,
  kind,
  place = "end",
  lead = false,
}: Pick<SettingRowShared, "label" | "mark" | "tone" | "crumb"> & { labelId?: string; kind: "control" | "link"; place?: "end" | "under" | "fill"; lead?: boolean }) {
  return (
    <span className={words({ place, lead: lead ? "yes" : "no" })}>
      {where === undefined ? null : (
        <span data-part="crumb" className={crumb()}>
          {where}
        </span>
      )}
      <span id={labelId} data-part="label" className={label()}>
        {name}
      </span>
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
export function SettingRow({ label: name, mark: line, tone, crumb: where, onUseDefault, back = "default", onOpen, place = "end", aside: after, asideAt = "end", landed = false, hint, children, ...div }: SettingRowProps) {
  const labelId = useId();
  const way = BACK[back];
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
  return (
    <div
      role="group"
      aria-labelledby={labelId}
      {...div}
      data-landed={landed ? "" : undefined}
      className={row({ kind: "control", tone, landed: landed ? "yes" : "no", align: place === "fill" ? "top" : "center" })}
    >
      <Words label={name} mark={line} tone={tone} crumb={where} labelId={labelId} kind="control" place={place} lead={asideAt === "name" && after !== undefined && after !== null} />
      {/* Beside a `fill` control the way back follows the chip at the line's end, so the controls start on one line. */}
      {place === "fill" ? null : useDefault}
      {asideAt !== "head" || after === undefined || after === null ? null : (
        <div data-part="aside" className={aside({ at: asideAt })}>
          {after}
        </div>
      )}
      <div data-part="control" className={slot({ place })}>
        {children}
      </div>
      {asideAt === "head" || after === undefined || after === null ? null : (
        <div data-part="aside" className={aside({ at: asideAt })}>
          {after}
        </div>
      )}
      {place === "fill" ? useDefault : null}
      {hint === undefined || hint === null ? null : (
        <div data-part="hint" className={hintLook()}>
          {hint}
        </div>
      )}
    </div>
  );
}
