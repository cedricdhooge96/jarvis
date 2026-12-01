import { useId, type ComponentProps, type ReactNode } from "react";
import { Adornment, type FieldBoxProps } from "./adornment";
import { FOCUS_RING, FOCUS_RING_INSET } from "./focusRing";
import { Label } from "./Label";
import { recipe } from "./recipe";
import { textLine } from "./textLine";
import { typingProps, type Typing } from "./typing";

/**
 * `.answer input` and `.field`: a lone input is the bordered field; with an adornment the border
 * moves to a box around the input and its slot (`.field`, `.answer .field input`). The input
 * keeps the UA's `normal` leading, which preflight's `font: inherit` would make the body's 1.5
 * (Ruling 5d): typed text then sits a pixel off.
 */
const textField = recipe({
  // Disabled (a remote client's desktop-only field): its text muted, and the pointer says so.
  base: "min-w-0 rounded-none bg-surface-field leading-[normal] text-fg disabled:cursor-not-allowed disabled:text-fg-muted",
  variants: {
    frame: {
      own: `min-h-11 flex-1 border border-edge px-3 font-body text-sm ${FOCUS_RING} max-wide:text-base`,
      // In its box the ring goes inside, where the box's border is; 44px tall on the phone (a touch target).
      boxed: `min-h-[42px] flex-1 max-wide:min-h-11 border-0 px-3 font-body text-sm ${FOCUS_RING_INSET} max-wide:text-base`,
      // `.start-form input`: the start screen's line, 48px tall in the mono face.
      line: `min-h-12 w-full border border-edge px-3 py-2.5 font-mono text-base placeholder:text-fg-muted ${FOCUS_RING}`,
      // A command typed in (the permission card's Always field): the own frame in the mono face, for text that is shell words.
      command: `min-h-11 w-full border border-edge px-3 font-mono text-sm ${FOCUS_RING} max-wide:text-base`,
      // A small whole number typed in (board 5.16's thresholds, "[80] %"): five figures wide, mono, centred.
      number: `min-h-11 w-20 border border-edge px-2 text-center font-mono text-sm tabular-nums ${FOCUS_RING} max-wide:text-base`,
      // A one-time code typed in (the pair screen's): the line, its text large and letter-spaced as `OneTimeCode` shows it.
      code: `min-h-12 w-full border border-edge px-3 py-2.5 font-mono text-2xl tracking-widest placeholder:text-fg-muted ${FOCUS_RING}`,
    },
  },
  defaults: { frame: "own" },
});

const box = recipe({
  base: "flex min-h-11 min-w-0 flex-1 border border-edge bg-surface-field",
  variants: {},
  defaults: {},
});

type TextFieldShared = Omit<ComponentProps<"input">, "className" | "style" | "children"> & {
  label: ReactNode;
  /** `caption` shows the label as the `.label` caption; `hidden` keeps it for assistive technology only. */
  labelLook?: "caption" | "hidden";
  /** The caption's `data-part` hook, for a caption the page changes (the start screen's `start-field-label`). */
  labelPart?: string;
  /** Why the value is refused; the input is described by it and marked invalid. */
  error?: ReactNode;
  /**
   * What the browser may do to typed text (`typing.ts`, issue #11): by default `verbatim` for the `line`, `code`,
   * `command` and `number` looks (no spelling, no autocorrect), `prose` for `answer`. A field of words a machine reads
   * in the `answer` look (an SSH alias, a folder) sets `verbatim`.
   */
  typing?: Typing;
};

export type TextFieldProps =
  /** The HUD's text field, alone or in a box with its adornments. */
  | (TextFieldShared & {
      look?: "answer";
      /** `TextField.Adornment`s, drawn inside the field's box after the input (`adornment.tsx`, shared with `TextArea`). */
      children?: ReactNode;
      /** The box's attach scope and file handlers; there is a box only with an adornment. */
      box?: FieldBoxProps;
    })
  /** The start screen's scope line (`.start-form input`), a one-time code's (`code`) or a command's (`command`): never boxed, so it takes no adornment and no box. */
  | (TextFieldShared & { look: "line" | "code" | "command" | "number"; children?: never; box?: never });

/**
 * A labelled text input: the label, the input (in a box with its adornments, if any) and the
 * error, linked by `useId`, `htmlFor` and `aria-describedby`. It renders siblings, so the
 * caller's layout places them. A hidden label sits with its input, in the box when there is
 * one.
 */
function TextFieldRoot({ label, labelLook = "caption", labelPart, look = "answer", error: problem, children, box: boxProps, id, typing, ...input }: TextFieldProps) {
  const ownId = useId();
  const inputId = id ?? ownId;
  const errorId = `${inputId}-error`;
  const hasError = problem !== undefined && problem !== null && problem !== false && problem !== "";
  const field = (
    <input
      id={inputId}
      {...typingProps(typing ?? (look === "answer" ? "prose" : "verbatim"))}
      {...input}
      aria-invalid={hasError ? true : input["aria-invalid"]}
      aria-describedby={hasError ? [errorId, input["aria-describedby"]].filter(Boolean).join(" ") : input["aria-describedby"]}
      className={textField({ frame: look === "line" || look === "code" || look === "command" || look === "number" ? look : children ? "boxed" : "own" })}
    />
  );
  const hiddenLabel =
    labelLook === "hidden" ? (
      <label className="sr-only" htmlFor={inputId}>
        {label}
      </label>
    ) : null;
  return (
    <>
      {labelLook === "caption" ? (
        <Label as="label" htmlFor={inputId} data-part={labelPart}>
          {label}
        </Label>
      ) : null}
      {children ? (
        <div {...boxProps} className={box()}>
          {hiddenLabel}
          {field}
          {children}
        </div>
      ) : (
        <>
          {hiddenLabel}
          {field}
        </>
      )}
      {hasError ? (
        <p className={textLine({ tone: "danger" })} id={errorId}>
          {problem}
        </p>
      ) : null}
    </>
  );
}

/** The unit after a `number` field, outside its box ("[80] %", "[10] Items": board 5.16's rule rows): the mono face. */
function Unit({ children }: { children: ReactNode }) {
  return (
    <span className="font-mono text-sm" data-part="unit">
      {children}
    </span>
  );
}

export const TextField = Object.assign(TextFieldRoot, { Adornment, Unit });
