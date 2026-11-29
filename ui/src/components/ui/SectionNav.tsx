import { useId, type ComponentProps } from "react";
import type { SectionId, SectionRow } from "../../model/settings/sections";
import { FOCUS_RING_INSET } from "./focusRing";
import { Label } from "./Label";
import { PRESSED } from "./pressed";
import { recipe } from "./recipe";
import { TextField } from "./TextField";

/** The nav: the rail (300px, on the panel, its right edge) or the phone's list (the column's width). */
const nav = recipe({
  base: "flex flex-col",
  variants: {
    look: {
      // 12px between its groups, measured when seven sections fit a 1440 × 900 window's rail with
      // no scroll.
      rail: "w-75 min-h-full gap-3 border-r border-edge bg-surface-panel p-4",
      list: "w-full gap-4",
    },
  },
  defaults: { look: "rail" },
});

/** The search field and Changed: one above the other in the rail, side by side in the list. */
const top = recipe({
  base: "flex gap-2",
  variants: { look: { rail: "flex-col", list: "items-center" } },
  defaults: { look: "rail" },
});

/** A row's button. `edge` is the rail's left edge, `frame` the list's card; the current one is filled with the accent and presses to the pressed step. */
const row = recipe({
  base: `flex w-full cursor-pointer items-center gap-3 text-left ${FOCUS_RING_INSET}`,
  variants: {
    look: {
      rail: "min-h-13 border-0 border-l-4 px-3 py-2",
      list: "min-h-15 border px-4 py-2.5",
    },
    state: {
      current: `bg-accent ${PRESSED.filled}`,
      rest: `hover:bg-accent-tint ${PRESSED.tint}`,
    },
    frame: {
      // The rail's: the left edge only.
      "rail-needs": "border-danger",
      // A machine that is down (P5-R31): red, as a fault.
      "rail-down": "border-danger",
      // Needs the user, in the attention tone (GitHub limited).
      "rail-heed": "border-attention",
      "rail-staged": "border-attention",
      "rail-plain": "border-transparent",
      // The list's: a card, edged and tinted by its mark.
      "list-needs": "border-danger bg-danger-tint",
      "list-down": "border-danger bg-danger-tint",
      "list-heed": "border-attention bg-attention-tint",
      "list-staged": "border-attention bg-attention-tint",
      "list-plain": "border-edge",
      "list-current": "border-accent bg-accent-tint",
    },
  },
  defaults: { look: "rail", state: "rest", frame: "rail-plain" },
});

/** The row's label (14px), dark on the accent fill. */
const label = recipe({
  base: "text-sm leading-normal",
  variants: { ink: { fill: "text-fg-on-fill", plain: "text-fg" } },
  defaults: { ink: "plain" },
});

/** The inline mono tag after the label: STAGED, MACHINE DOWN, NEEDS YOU, READ ONLY. */
const tag = recipe({
  base: "font-mono text-xs tracking-widest uppercase",
  variants: {
    tone: {
      fill: "text-fg-on-fill",
      staged: "text-attention",
      needs: "text-danger",
      down: "text-danger",
      heed: "text-attention",
      readOnly: "text-fg-muted",
    },
  },
  defaults: { tone: "readOnly" },
});

/** The state line under the label: mono, 12px in the rail and 14px in the list; muted, green when good, red when it needs you. */
const state = recipe({
  base: "font-mono",
  variants: {
    look: { rail: "text-xs", list: "text-sm" },
    tone: {
      fill: "text-fg-on-fill",
      plain: "text-fg-muted",
      good: "text-success",
      attention: "text-attention",
      danger: "text-danger",
    },
  },
  defaults: { look: "rail", tone: "plain" },
});

/** Changed from default: a bordered row in the rail, a chip beside the search in the list. */
const changedEntry = recipe({
  base: `flex min-h-11 cursor-pointer items-center gap-3 border ${FOCUS_RING_INSET}`,
  variants: {
    look: {
      rail: "w-full justify-between px-3 text-left text-sm leading-normal",
      list: "shrink-0 px-3 font-mono text-sm tracking-widest uppercase",
    },
    state: {
      current: `border-accent bg-accent text-fg-on-fill ${PRESSED.filled}`,
      rest: `border-edge text-fg hover:bg-accent-tint ${PRESSED.tint}`,
    },
  },
  defaults: { look: "rail", state: "rest" },
});

const count = recipe({
  base: "font-mono",
  // Gold while something differs from its default; muted at zero, as there is nothing to look at.
  variants: { ink: { fill: "text-fg-on-fill", plain: "text-attention", zero: "text-fg-muted" } },
  defaults: { ink: "plain" },
});

/** The arrow at a list row's right, a sign only. */
const arrow = recipe({ base: "ml-auto font-mono text-fg-muted", variants: {}, defaults: {} });

const rows = recipe({
  base: "flex flex-col",
  variants: { look: { rail: "gap-1", list: "gap-2" } },
  defaults: { look: "rail" },
});

const TAGS = { staged: (staged: number) => ` · ${staged} staged`, down: () => " · machine down", needs: () => " · needs you", readOnly: () => " · read only" } as const;

export type SectionNavProps = Omit<ComponentProps<"nav">, "className" | "style" | "children" | "onChange"> & {
  /** The registry's rows (`sectionRows`), in their order; a group's caption heads its first row. */
  rows: readonly SectionRow[];
  /** The section showing beside the rail (`aria-current`); none on the phone's list. */
  current: SectionId | null;
  onOpen(id: SectionId): void;
  /** `rail` beside the section at the wide breakpoint; `list` the phone's first screen. */
  look: "rail" | "list";
  /** The search field's text, which the caller turns into results. */
  search: { value: string; onChange(value: string): void };
  /** Changed from default: how many, whether it is showing, and its press. */
  changed: { count: number; current: boolean; onOpen(): void };
};

/** The rows in runs of one group, in their order. */
function groupsOf(sectionRows: readonly SectionRow[]): { group: SectionRow["group"]; rows: SectionRow[] }[] {
  const groups: { group: SectionRow["group"]; rows: SectionRow[] }[] = [];
  for (const each of sectionRows) {
    const last = groups.at(-1);
    if (last?.group === each.group) {
      last.rows.push(each);
    } else {
      groups.push({ group: each.group, rows: [each] });
    }
  }
  return groups;
}

/**
 * Settings' sections from one list of rows (`sectionRows`): the rail beside the section at the
 * wide breakpoint, and the phone's first screen as a list of cards. Above the groups, the search
 * field and Changed from default. A row is a button (`data-action="open-section"`,
 * `data-section`): its label with one mark's tag, and its state line; the current one is
 * `aria-current` and filled with the accent.
 */
export function SectionNav({ rows: sectionRows, current, onOpen, look, search, changed, ...rest }: SectionNavProps) {
  const groupId = useId();
  return (
    <nav aria-label="Settings sections" {...rest} data-part="settings-nav" className={nav({ look })}>
      <div className={top({ look })}>
        <TextField
          type="search"
          label="Search"
          labelLook={look === "rail" ? "caption" : "hidden"}
          placeholder="port, merge, machine…"
          data-part="settings-search"
          value={search.value}
          onChange={(event) => search.onChange(event.currentTarget.value)}
          onKeyDown={(event) => {
            // Escape clears what was typed and stops there; in an empty field it goes on (the dialog's).
            if (event.key === "Escape" && !event.nativeEvent.isComposing && search.value !== "") {
              event.preventDefault();
              search.onChange("");
            }
          }}
        />
        <button
          type="button"
          data-action="open-section"
          data-section="changed"
          aria-current={changed.current ? "true" : undefined}
          className={changedEntry({ look, state: changed.current ? "current" : "rest" })}
          onClick={changed.onOpen}
        >
          {look === "rail" ? "Changed from default" : "Changed"}
          <span data-part="count" className={count({ ink: changed.current ? "fill" : changed.count === 0 ? "zero" : "plain" })}>
            {changed.count}
          </span>
        </button>
      </div>
      {groupsOf(sectionRows).map(({ group, rows: groupRows }) => (
        <div key={group} className="flex flex-col gap-1.5">
          <Label as="p" id={`${groupId}-${group}`}>
            {group}
          </Label>
          <ul aria-labelledby={`${groupId}-${group}`} className={rows({ look })}>
            {groupRows.map((each) => (
              <li key={each.id}>
                <SectionNavRow row={each} isCurrent={each.id === current} look={look} onOpen={onOpen} />
              </li>
            ))}
          </ul>
        </div>
      ))}
    </nav>
  );
}

/**
 * One section as a link outside the nav (Search's sections, spec §6): the list's card, its label,
 * tag and state line, its arrow, the same `open-section` button.
 */
export function SectionLink({ row: each, onOpen }: { row: SectionRow; onOpen(id: SectionId): void }) {
  return <SectionNavRow row={each} isCurrent={false} look="list" onOpen={onOpen} />;
}

function SectionNavRow({ row: each, isCurrent, look, onOpen }: { row: SectionRow; isCurrent: boolean; look: SectionNavProps["look"]; onOpen(id: SectionId): void }) {
  // NEEDS YOU in the row's own tone: red, or gold where the need is a warning (GitHub limited).
  const mark = each.mark === "needs" && each.tone === "attention" ? "heed" : (each.mark ?? "plain");
  // The rail fills the current row; the list edges it in the accent.
  const filled = isCurrent && look === "rail";
  const frame = look === "rail" ? (`rail-${mark === "readOnly" ? "plain" : mark}` as const) : isCurrent ? "list-current" : (`list-${mark === "readOnly" ? "plain" : mark}` as const);
  return (
    <button
      type="button"
      data-action="open-section"
      data-section={each.id}
      aria-current={isCurrent ? "true" : undefined}
      className={row({ look, state: filled ? "current" : "rest", frame })}
      onClick={() => onOpen(each.id)}
    >
      <span className="flex min-w-0 flex-col gap-0.5">
        <span>
          <span data-part="label" className={label({ ink: filled ? "fill" : "plain" })}>
            {each.label}
          </span>
          {each.mark === null ? null : (
            <span data-part="tag" className={tag({ tone: filled ? "fill" : mark === "plain" ? "readOnly" : mark })}>
              {TAGS[each.mark](each.staged)}
            </span>
          )}
        </span>
        <span data-part="state" className={state({ look, tone: filled ? "fill" : each.tone })}>
          {each.state}
        </span>
      </span>
      {look === "list" ? (
        <span data-part="arrow" aria-hidden="true" className={arrow()}>
          {">"}
        </span>
      ) : null}
    </button>
  );
}
