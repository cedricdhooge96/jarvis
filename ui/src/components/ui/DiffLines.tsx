import { useId, type ComponentProps } from "react";
import { draftBox } from "./draftBox";
import { recipe } from "./recipe";

/** One difference: its mark (added, changed, removed) and its words, as the model words it (`model/flowFile.ts`). */
export type DiffLine = { mark: "added" | "changed" | "removed"; text: string };

/** Each mark's sign and its colour (board 3.8's `.gr` `+` and `.go` `~`; a removal in the danger tone). */
const MARKS = {
  added: { sign: "+", tone: "text-success" },
  changed: { sign: "~", tone: "text-attention" },
  removed: { sign: "−", tone: "text-danger" },
} as const;

const sign = recipe({
  base: "inline-block w-3 flex-none font-semibold",
  variants: { mark: { added: MARKS.added.tone, changed: MARKS.changed.tone, removed: MARKS.removed.tone } },
  defaults: { mark: "changed" },
});

export type DiffLinesProps = Omit<ComponentProps<"ul">, "className" | "style" | "children"> & {
  /** The list's name (not shown: the card's or the panel's words say it): "3 differences". */
  label: string;
  lines: readonly DiffLine[];
  /** What the box says with no line: "No change from the default."; none by default. */
  empty?: string;
};

/**
 * Board 3.8's difference box (user-flow P4 Task 15, D23: the flow file's card, Compare with default, History and
 * Import): the boards' `.draft.mono` box, one line a difference, its sign first (`+` green added, `~` gold changed, `−`
 * red removed) with the sign's word for a screen reader, the words wrapping anywhere. A list named by `label`.
 */
export function DiffLines({ label, lines, empty, ...ul }: DiffLinesProps) {
  const id = useId();
  return (
    <ul aria-label={label} {...ul} className={`${draftBox({ face: "mono" })} m-0 flex list-none flex-col gap-1 leading-relaxed`}>
      {lines.length === 0 && empty !== undefined ? <li data-part="empty">{empty}</li> : null}
      {lines.map((line, index) => (
        // A line may repeat, so its place is part of its key.
        <li key={`${id}:${index}:${line.text}`} data-mark={line.mark} className="flex min-w-0 gap-2">
          <span data-part="mark" aria-hidden="true" className={sign({ mark: line.mark })}>
            {MARKS[line.mark].sign}
          </span>
          <span className="min-w-0">
            <span className="sr-only">{`${line.mark}: `}</span>
            {line.text}
          </span>
        </li>
      ))}
    </ul>
  );
}
