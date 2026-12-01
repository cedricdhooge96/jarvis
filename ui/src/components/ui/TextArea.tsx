import { useId, useLayoutEffect, type ComponentProps, type ReactNode } from "react";
import { Adornment, type FieldBoxProps } from "./adornment";
import { Label } from "./Label";
import { recipe } from "./recipe";
import { textLine } from "./textLine";
import { FOCUS_RING } from "./focusRing";
import { typingProps, type Typing } from "./typing";

/**
 * A multi-line field in one of five looks: `note`, the QA card's red-bordered note on a failed
 * test (`.qa-note`); `field`, the add dialog's request text
 * (`.dialog textarea`), which keeps the UA's `normal` leading; and `code`, prompt text the user
 * owns (a full prompt's editable text; the Skills section that first wore it went in user-flow P4), in the mono face, tall (at most 20rem below the wide
 * breakpoint, so it fits a phone over the Apply bar), its lines wrapped as typed; and `command`, shell words the
 * user cuts from the end (the permission card's Always field): the mono face, one row to begin with, then it wraps
 * anywhere and grows with its text, so the whole entry shows at any width and is never scrolled; and `lines`, links or
 * references one per line (Paste links). `field`, `lines` and `command` show no resize grip, as no board draws one
 * (parity M4: Paste links, the draft's What and Done when, the Plan card's Change, a Setup row's text); `note` and
 * `code` grow downwards by the user's drag (`resize-y`). `page` is `code` with no grip: the full-prompt editor and
 * Import's file field, which take the height that is left and scroll by themselves (pick S2-A, parity M3 of P4).
 */
const textArea = recipe({
  base: `box-border w-full rounded-none bg-surface-field text-fg ${FOCUS_RING}`,
  variants: {
    look: {
      note: "min-h-16 resize-y border border-danger p-2.5 font-body text-sm",
      field: "min-h-11 resize-none border border-edge px-3 py-2.5 font-body text-base leading-[normal]",
      command: "min-h-11 resize-none overflow-hidden border border-edge px-3 py-2.5 font-mono text-sm leading-normal [overflow-wrap:anywhere] whitespace-pre-wrap max-wide:text-base",
      // Lines of links or references, one per line (board 4.1's Paste links): the field in the mono face, its lines apart.
      lines: "min-h-11 resize-none border border-edge px-3 py-2.5 font-mono text-sm leading-relaxed [overflow-wrap:anywhere] max-wide:text-base",
      code: "min-h-60 resize-y border border-edge p-3 max-wide:max-h-80 wide:min-h-80 font-mono text-sm leading-normal whitespace-pre-wrap",
      // `code` with no grip: a field that takes the page's height and scrolls by itself (pick S2-A, parity M3 of P4).
      page: "min-h-60 resize-none border border-edge p-3 max-wide:max-h-80 wide:min-h-80 font-mono text-sm leading-normal whitespace-pre-wrap",
    },
  },
  defaults: { look: "note" },
});

/**
 * `.text-field`: the box a field with an adornment sits in. The adornment, a control, takes the
 * bottom right 1px in from the border (`.text-field .clip`) and covers the resize grip, so the
 * field keeps its rows and its text keeps clear of it
 * (`.text-field:has(.clip:not([hidden])) textarea`).
 */
const box = recipe({
  base: "relative [&>button]:absolute [&>button]:right-px [&>button]:bottom-px [&>textarea]:block [&>textarea]:resize-none [&>textarea]:pr-13",
  variants: {},
  defaults: {},
});

export type TextAreaProps = Omit<ComponentProps<"textarea">, "className" | "style" | "children"> & {
  /** The `.label` caption that names the field. */
  label: ReactNode;
  /** `caption` (default) shows it; `hidden` keeps it for a screen reader only (a `SettingRow`'s label names the field). */
  labelLook?: "caption" | "hidden";
  /** `note` (the QA card's fail note, the default), `field` (the add dialog's request text), `lines` (links or references, one per line, in the mono face), `code` (prompt text the user owns) or `command` (a command typed in, grown to its text). */
  look?: "note" | "field" | "lines" | "code" | "page" | "command";
  /** Why the value is refused; the field is described by it and marked invalid. */
  error?: ReactNode;
  /** `TextArea.Adornment`s, drawn inside the field at its bottom right. */
  children?: ReactNode;
  /** The box's attach scope and file handlers; there is a box only with an adornment. */
  box?: FieldBoxProps;
  /**
   * What the browser may do to typed text (`typing.ts`, issue #11): by default `verbatim` for every look but `note`
   * (a command, a Part's checks, an agent's instructions, a prompt, links: no spelling, no autocorrect), `prose` for
   * `note`. A prose field in the `field` look (the draft's What, a plan's Change) sets `prose`.
   */
  typing?: Typing;
};

/** Sets a textarea's height to its text, now and whenever its width (so its wrapping) changes; returns how to stop. */
function growTo(area: HTMLTextAreaElement): () => void {
  const fit = () => {
    area.style.height = "auto";
    // The box includes its border, which the scroll height does not.
    area.style.height = `${area.scrollHeight + area.offsetHeight - area.clientHeight}px`;
  };
  let width = -1;
  fit();
  const watch = new ResizeObserver(() => {
    if (area.clientWidth !== width) {
      width = area.clientWidth;
      fit();
    }
  });
  watch.observe(area);
  return () => watch.disconnect();
}

/**
 * A labelled multi-line field: the caption, the textarea (in a box with its adornments, if any)
 * and the error, linked by `useId`, `htmlFor` and `aria-describedby`. It renders siblings, so
 * the caller's layout places them.
 */
function TextAreaRoot({ label, labelLook = "caption", look = "note", error: problem, children, box: boxProps, id, typing, ...textarea }: TextAreaProps) {
  const ownId = useId();
  const fieldId = id ?? ownId;
  const errorId = `${fieldId}-error`;
  const hasError = problem !== undefined && problem !== null && problem !== false && problem !== "";
  const text = textarea.value;
  useLayoutEffect(() => {
    // The field by its id, so the caller's own `ref` stays the field's one ref and is set before this runs.
    const area = look === "command" ? document.getElementById(fieldId) : null;
    return area instanceof HTMLTextAreaElement ? growTo(area) : undefined;
  }, [fieldId, look, text]);
  const field = (
    <textarea
      id={fieldId}
      rows={look === "command" ? 1 : undefined}
      {...typingProps(typing ?? (look === "note" ? "prose" : "verbatim"))}
      {...textarea}
      aria-invalid={hasError ? true : textarea["aria-invalid"]}
      aria-describedby={hasError ? [errorId, textarea["aria-describedby"]].filter(Boolean).join(" ") : textarea["aria-describedby"]}
      className={textArea({ look })}
    />
  );
  return (
    <>
      {labelLook === "caption" ? (
        <Label as="label" htmlFor={fieldId}>
          {label}
        </Label>
      ) : (
        <label className="sr-only" htmlFor={fieldId}>
          {label}
        </label>
      )}
      {children ? (
        <div {...boxProps} className={box()}>
          {field}
          {children}
        </div>
      ) : (
        field
      )}
      {hasError ? (
        <p className={textLine({ tone: "danger" })} id={errorId}>
          {problem}
        </p>
      ) : null}
    </>
  );
}

export const TextArea = Object.assign(TextAreaRoot, { Adornment });
