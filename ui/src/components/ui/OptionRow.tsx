import { createContext, use, useState, type ComponentProps, type KeyboardEvent, type ReactNode } from "react";
import { useHelp } from "./Help";
import { recipe } from "./recipe";
import { FOCUS_RING } from "./focusRing";
import { PRESSED } from "./pressed";

/** The option's words, between its letter and the row's end. */
const WORDS = "min-w-0 flex-1";

/*
 * One option of a Question. On an open card it is a button
 * that answers when pressed (`optionMarkup`); on an answered card, opened from its row, it is a
 * read-only `div.opt` (`readOnlyOptionMarkup`). The recommended option's edge and tag are gold (`.opt.rec`; its letter stays muted), the
 * chosen one cyan (`.opt.chosen`, which outranks it). The read-only rows have their own recipe
 * (`staticRow`): no pointer and no hover, so nothing looks pressable; the answer cyan with its
 * ANSWER tag, the rest muted behind a dashed edge.
 */
// Boards 6.2 and 6.5 (`.opt`): a plain row on the card's own ground, its letter and words centred; no radio circle.
const optionRow = recipe({
  base: `flex min-h-12 w-full cursor-pointer items-center gap-3 border bg-transparent px-3.5 py-2.5 text-left font-body text-sm text-fg hover:enabled:border-accent-hover ${PRESSED.tint} disabled:cursor-not-allowed ${FOCUS_RING}`,
  variants: {
    state: {
      plain: "border-edge",
      recommended: "border-state-question",
      chosen: "border-accent",
    },
  },
  defaults: { state: "plain" },
});

/** An answered card's option: the answer, or one of the others. */
const staticRow = recipe({
  base: "flex min-h-12 w-full items-baseline gap-3 border bg-transparent px-3.5 py-2.5 text-left font-body text-sm",
  variants: {
    state: {
      answer: "border-accent text-fg",
      other: "border-dashed border-edge text-fg-muted",
    },
  },
  defaults: { state: "other" },
});

/** `.opt .l`: every letter muted, the recommended option's too (its edge and its tag say it). */
const LETTER = "font-mono text-fg-muted";

type OptionState = {
  /** "A", "B", …: the option's place. */
  letter: string;
  /** The option Jarvis recommends. */
  recommended: boolean;
  /** The option that was the answer. */
  chosen: boolean;
};

function stateOf({ recommended, chosen }: OptionState) {
  return chosen ? "chosen" : recommended ? "recommended" : "plain";
}

function Letter({ letter }: Pick<OptionState, "letter">) {
  return <span className={LETTER}>{letter}</span>;
}

/** An open card's words and tag after the letter: the option, and RECOMMENDED on Jarvis's pick. */
function Words({ recommended, children }: Pick<OptionState, "recommended"> & { children: ReactNode }) {
  return (
    <>
      <span className={WORDS}>{children}</span>
      {recommended ? (
        <span className="font-mono text-xs tracking-widest text-state-question max-wide:text-sm/[inherit]">RECOMMENDED</span>
      ) : null}
    </>
  );
}

export type OptionRowProps = Omit<ComponentProps<"button">, "className" | "style" | "type"> & OptionState;

/** An open card's option: always `type="button"`, and no `aria-pressed` (it answers, it does not toggle). */
function OptionRowRoot({ letter, recommended, chosen, children, ...button }: OptionRowProps) {
  return (
    <button type="button" {...button} className={optionRow({ state: stateOf({ letter, recommended, chosen }) })}>
      <Letter letter={letter} />
      <Words recommended={recommended}>{children}</Words>
    </button>
  );
}

/** An answered card's option, read-only: a `div` with no RECOMMENDED tag, the answer tagged ANSWER. */
function OptionRowStatic({ letter, chosen, children }: OptionState & { children: ReactNode }) {
  return (
    <div className={staticRow({ state: chosen ? "answer" : "other" })}>
      <Letter letter={letter} />
      <span className={WORDS}>{children}</span>
      {chosen ? <span className="font-mono text-xs tracking-widest text-accent max-wide:text-sm/[inherit]">ANSWER</span> : null}
    </div>
  );
}

/** The group's options, stacked as `Card.Options` stacks them. */
const radioGroup = recipe({ base: "grid gap-2", variants: {}, defaults: {} });

type GroupState = { stop: number; setStop(index: number): void };

const GroupContext = createContext<GroupState | null>(null);

const STEPS: Partial<Record<string, 1 | -1>> = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 };

export type OptionRowGroupProps = Omit<ComponentProps<"div">, "className" | "style" | "role" | "onKeyDown"> & {
  /** The option that is the tab stop until the focus moves: the recommended one, else the first. */
  initial: number;
  /** Its `OptionRow.Radio` rows. */
  children: ReactNode;
};

/**
 * A Question's options as a radio group (`role="radiogroup"`, named by the caller's `aria-label` or
 * `aria-labelledby`): one of them is the answer. Its rows are `OptionRow.Radio`; one is the tab stop (`initial`, then
 * the last one focused), and the arrow keys, Home and End move the focus and the stop, wrapping at the ends. Choosing
 * an option sends it, so the arrows only move the focus (unlike a form's radios, they never choose): Space, Enter
 * or a press chooses.
 */
function OptionRowGroup({ initial, children, ...div }: OptionRowGroupProps) {
  const [stop, setStop] = useState(initial);
  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    const radios = [...event.currentTarget.querySelectorAll<HTMLButtonElement>("[role=radio]")];
    const from = radios.indexOf(event.target as HTMLButtonElement);
    const step = STEPS[event.key];
    const to = event.key === "Home" ? 0 : event.key === "End" ? radios.length - 1 : step === undefined || from < 0 ? null : (from + step + radios.length) % radios.length;
    if (to === null) {
      return;
    }
    event.preventDefault();
    radios[to]?.focus();
  }
  return (
    <GroupContext value={{ stop, setStop }}>
      <div {...div} role="radiogroup" className={radioGroup()} onKeyDown={onKeyDown}>
        {children}
      </div>
    </GroupContext>
  );
}

export type OptionRowRadioProps = Omit<ComponentProps<"button">, "className" | "style" | "type" | "role" | "tabIndex"> &
  Omit<OptionState, "letter"> & {
    /** The option's place: its letter ("A", "B", …) and its turn under the arrow keys. */
    index: number;
  };

/** An open card's option inside an `OptionRow.Group`: a `radio` that answers when pressed, `aria-checked` the chosen one. */
function OptionRowRadio({ index, recommended, chosen, children, onFocus, ...button }: OptionRowRadioProps) {
  const group = use(GroupContext);
  if (group === null) {
    throw new Error("OptionRow.Radio is used outside an OptionRow.Group");
  }
  const state = stateOf({ letter: "", recommended, chosen });
  return (
    <button
      type="button"
      {...button}
      role="radio"
      aria-checked={chosen}
      tabIndex={group.stop === index ? 0 : -1}
      onFocus={(event) => {
        group.setStop(index);
        onFocus?.(event);
      }}
      className={optionRow({ state })}
    >
      <Letter letter={String.fromCharCode(65 + index)} />
      <Words recommended={recommended}>{children}</Words>
    </button>
  );
}

/**
 * A Question's option: `OptionRow` on an open card (a confirm's), `OptionRow.Radio` in an `OptionRow.Group` (a
 * choice's options, one of which is the answer), `OptionRow.Static` on an answered one.
 */
/**
 * An approach's words inside a row (board 5.7's Approaches): its name in bold over its note in muted small text, which
 * says what it costs. With no note, the name alone.
 */
function OptionRowApproach({ name, note }: { name: string; note: string | null }) {
  return (
    <span className="flex flex-col gap-0.5">
      <b data-part="approach-name" className="font-semibold">
        {name}
      </b>
      {note === null ? null : (
        <span data-part="approach-note" className="text-xs text-fg-muted max-wide:text-sm/[inherit]">
          {note}
        </span>
      )}
    </span>
  );
}

/** The recommended row and its ? on one line (the ? at its end, the row the rest), the words under both. */
const whyRow = recipe({ base: "grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-1 gap-y-2", variants: {}, defaults: {} });

/** A line of the help's words: the reason in the text's colour, its evidence under it in mono (a file and line reads as one). */
const whyLine = recipe({
  base: "block",
  variants: { part: { reason: "text-fg", evidence: "mt-1 font-mono [overflow-wrap:anywhere]" } },
  defaults: { part: "reason" },
});

/**
 * The recommended option with why Jarvis recommends it (issue #25): its row (an `OptionRow` or an `OptionRow.Radio`), a ?
 * at the end of the row's line ("About the recommendation", `useHelp`, issue #6: a press, a tap, Enter or Space opens it,
 * never a hover), and under the row, while open, the reason over its evidence. The ? is the row's sibling, never inside
 * it: a button holds no button. In an `OptionRow.Group` the arrows still move between the radios only.
 */
function OptionRowWhy({ why, evidence, children }: { why: string; evidence: string | null; children: ReactNode }) {
  const help = useHelp(
    "the recommendation",
    <>
      <span className={whyLine({ part: "reason" })}>{why}</span>
      {evidence ? <span className={whyLine({ part: "evidence" })}>{evidence}</span> : null}
    </>,
  );
  return (
    <div data-part="recommendation" className={whyRow()}>
      {children}
      {help.toggle}
      {help.text}
    </div>
  );
}

export const OptionRow = Object.assign(OptionRowRoot, {
  Static: OptionRowStatic,
  Group: OptionRowGroup,
  Radio: OptionRowRadio,
  Approach: OptionRowApproach,
  Why: OptionRowWhy,
});
