import { useId, type ComponentProps, type ReactNode } from "react";
import { PAIR_COLUMNS } from "./gridColumns";
import { Label } from "./Label";
import { recipe } from "./recipe";
import { textLine } from "./textLine";

/** The words over a section's actions (spec §5): what they do happens on the press, never through Apply. */
export const ACTIONS_LABEL = "Actions · act at once, not staged";

/** The group: in a row the label at the start and the buttons at the end, wrapping under it when the line is short; in a list the label over the list. */
const group = recipe({
  base: "flex min-w-0",
  variants: { look: { row: "flex-wrap items-center gap-x-4 gap-y-2", list: "flex-col gap-2" } },
  defaults: { look: "row" },
});
const buttons = recipe({ base: "ml-auto flex min-w-0 flex-wrap items-center gap-2", variants: {}, defaults: {} });

/** The list: its actions two side by side from 1440 (issue #60, `PAIR_COLUMNS`), one under another on a phone. */
const list = recipe({ base: `m-0 grid list-none items-stretch gap-2 p-0 ${PAIR_COLUMNS}`, variants: {}, defaults: {} });
/** One action, a bordered box: its words, and its button at the line's end, under the words on a short line. */
const item = recipe({ base: "flex min-w-0 flex-wrap items-center gap-x-4 gap-y-2 border border-edge bg-surface-page p-3", variants: {}, defaults: {} });
const words = recipe({ base: "flex min-w-0 flex-1 basis-60 flex-col gap-0.5", variants: {}, defaults: {} });
const title = recipe({ base: "font-semibold text-fg", variants: {}, defaults: {} });
const action = recipe({ base: "ml-auto flex flex-none items-center", variants: {}, defaults: {} });

/** Verbs as a list in words: "pair and revoke", "import, replace and remove". */
function inWords(verbs: readonly string[]): string {
  return verbs.length < 2 ? verbs.join("") : `${verbs.slice(0, -1).join(", ")} and ${verbs.at(-1) ?? ""}`;
}

/** A section's own subject and the verbs its buttons do: the row names them, and says they act at once. */
export type ActionsSubject = { subject: string; verbs: readonly [string, ...string[]] };

/** The row's words: `ACTIONS_LABEL`, or the subject and its verbs, which always end in "act at once" (spec §5). */
export function actionsLabel(of?: ActionsSubject): string {
  if (of === undefined) {
    return ACTIONS_LABEL;
  }
  return `${of.subject} · ${inWords(of.verbs)} ${of.verbs.length === 1 ? "acts" : "act"} at once`;
}

export type ActionsRowProps = { children: ReactNode } & (ActionsSubject | { subject?: never; verbs?: never });

/**
 * A Settings section's actions (Re-check all, Import, Pair): a group named by `ACTIONS_LABEL`, in the
 * caption's mono capitals, apart from the staged settings. A section whose actions head a list of
 * its own names their `subject` and `verbs` instead ("Paired devices · pair and revoke act at
 * once"): the row builds the words, so no caller can drop what says they act at once.
 */
export function ActionsRow({ children, ...of }: ActionsRowProps) {
  const label = of.subject === undefined ? actionsLabel() : actionsLabel({ subject: of.subject, verbs: of.verbs });
  return (
    <ActionsGroup label={label} look="row">
      <div className={buttons()}>{children}</div>
    </ActionsGroup>
  );
}

/** The group both forms share: named by its label, which it shows first in the caption's capitals. */
function ActionsGroup({ label, look, children }: { label: string; look: "row" | "list"; children: ReactNode }) {
  const labelId = useId();
  return (
    <div role="group" aria-labelledby={labelId} className={group({ look })}>
      <Label id={labelId}>{label}</Label>
      {children}
    </div>
  );
}

/**
 * The same group as a list (Settings Task 10, About and Quit): `ACTIONS_LABEL` over a list of bordered
 * `ActionsList.Item`s, side by side as the width grows, each an action's title, one sentence of what it does, and its button.
 */
function ActionsListRoot({ children }: { children: ReactNode }) {
  return (
    <ActionsGroup label={actionsLabel()} look="list">
      <ul className={list()}>{children}</ul>
    </ActionsGroup>
  );
}

export type ActionsListItemProps = Omit<ComponentProps<"li">, "className" | "style" | "children" | "title"> & {
  /** What the action is: "Quit Jarvis". */
  title: string;
  /** One sentence of what it does: "Stops the engine and the Remote HUD." */
  detail: string;
  /** Its button. */
  children: ReactNode;
};

/** One action of an `ActionsList`; its `data-*` go on the row. */
function ActionsListItem({ title: name, detail, children, ...row }: ActionsListItemProps) {
  return (
    <li {...row} className={item()}>
      <div className={words()}>
        <span className={title()}>{name}</span>
        <span className={textLine({ tone: "muted" })}>{detail}</span>
      </div>
      <div className={action()}>{children}</div>
    </li>
  );
}

/** `ActionsRow`'s list form: an action per row, its words beside its button. */
export const ActionsList = Object.assign(ActionsListRoot, { Item: ActionsListItem });
