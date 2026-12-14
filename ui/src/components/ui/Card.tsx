import { createContext, Fragment, use, useId, type ComponentProps, type ReactNode } from "react";
import type { AskKind } from "../../model/ask";
import { QUESTION_FRAME, QUESTION_GLOW, QUESTION_INK, QUESTION_RULE } from "./questionFrame";
import { recipe } from "./recipe";
import { draftBox } from "./draftBox";
import { FOCUS_RING } from "./focusRing";
import { PRESSED } from "./pressed";
import { textLine } from "./textLine";

/*
 * An open or closed Question's card in its kind's colour (board 0.2 c, `flow.css` `.card.k-*`): its frame
 * (`QUESTION_FRAME`, 1px all round, a permission prompt's dashed) over its kind's tint.
 */
const card = recipe({
  base: "flex flex-col gap-3 border p-5 motion-reduce:animate-none max-wide:gap-2.5 max-wide:p-3.5",
  variants: {
    kind: {
      start: `${QUESTION_FRAME.start} bg-state-start-tint`,
      question: `${QUESTION_FRAME.question} bg-state-question-tint`,
      review: `${QUESTION_FRAME.review} bg-state-review-tint`,
      permission: `${QUESTION_FRAME.permission} bg-state-permission-tint`,
      plan: `${QUESTION_FRAME.plan} bg-state-plan-tint`,
      report: `${QUESTION_FRAME.report} bg-state-report-tint`,
      design: `${QUESTION_FRAME.design} bg-state-design-tint`,
      qa: `${QUESTION_FRAME.qa} bg-state-qa-tint`,
      merge: `${QUESTION_FRAME.merge} bg-state-merge-tint`,
      setup: `${QUESTION_FRAME.setup} bg-state-setup-tint`,
    },
    /*
     * The card's motion. A card that just arrived plays `card-enter` once; then, while its Question still takes an
     * answer, it glows in its kind's colour (`flow.css` `.st-cb`: `--card-glow`, 2.4 s, a permission's 1.2 s). A
     * closed card stands still, and with reduced motion nothing runs (the base's `motion-reduce:animate-none`).
     */
    move: {
      still: "",
      enter: "animate-card-enter",
      ...QUESTION_GLOW,
    },
  },
  defaults: { kind: "question", move: "still" },
});

/** `.card-head .top`: the label and the time, both in the kind's colour (R17), in the mono face. */
const head = recipe({
  base: "flex flex-wrap justify-between gap-x-6 gap-y-1 font-mono text-xs tracking-widest uppercase max-wide:text-sm/[inherit]",
  variants: {
    kind: QUESTION_INK,
  },
  defaults: { kind: "question" },
});

/** `Card.Status`: the attention line (`textLine`, a whole shared string) in the mono face, at Tailwind's `tracking-wide`. */
const statusLine = recipe({ base: `${textLine({ tone: "attention" })} font-mono tracking-wide`, variants: {}, defaults: {} });

/** A labelled field of the Plan card (board 5.2): its label in the kind's ink, mono capitals, over its words. */
const fieldLabel = recipe({
  base: "font-mono text-xs tracking-widest uppercase max-wide:text-sm/[inherit]",
  variants: { kind: QUESTION_INK },
  defaults: { kind: "question" },
});

/** The rule above each detail section, in the kind's edge. */
const rule = recipe({
  base: "flex flex-col gap-1.5 border-t pt-2",
  variants: { kind: QUESTION_RULE },
  defaults: { kind: "question" },
});

/** The foot: the same rule, then a row of its words and its fold. */
const foot = recipe({
  base: "flex items-center justify-between gap-3 border-t pt-2 text-sm text-fg-muted",
  variants: { kind: QUESTION_RULE },
  defaults: { kind: "question" },
});

/**
 * `Card.Strip`: a gold bordered strip under the fields, for a point the user decides on (board 5.9, Decision D13 U1 B:
 * with no second opinion the user carries more). `doubt`: solid on the gold tint (the reviewer's doubt); `missing`: a
 * dashed edge on the dark fill, as MACHINE DOWN's, something is missing ("no review", P3 D1, L2 B). Both stay gold.
 */
const strip = recipe({
  base: "flex flex-col gap-1 border border-attention px-2.5 py-2",
  variants: { look: { doubt: "bg-attention-tint", missing: "border-dashed bg-surface-field" } },
  defaults: { look: "doubt" },
});
const stripLabel = recipe({
  base: "font-mono text-xs tracking-widest text-attention uppercase max-wide:text-sm/[inherit]",
  variants: {},
  defaults: {},
});
const stripText = recipe({ base: "flex flex-col gap-1 text-sm text-attention-soft [overflow-wrap:anywhere]", variants: {}, defaults: {} });

/** `Card.Fold`: the foot's "+ Detail", mono capitals in the kind's ink; 44px tall on a phone. */
const fold = recipe({
  base: `shrink-0 cursor-pointer border-0 bg-transparent p-0 font-mono text-xs tracking-widest whitespace-nowrap uppercase max-wide:min-h-11 max-wide:min-w-11 max-wide:text-sm/[inherit] ${PRESSED.tint} ${FOCUS_RING}`,
  variants: { kind: QUESTION_INK },
  defaults: { kind: "question" },
});

type CardState = { kind: AskKind; titleId: string };

const CardContext = createContext<CardState | null>(null);

function useCard(part: string): CardState {
  const state = use(CardContext);
  if (state === null) {
    throw new Error(`Card.${part} is used outside a Card`);
  }
  return state;
}

export type CardProps = Omit<ComponentProps<"article">, "className" | "style" | "aria-labelledby"> & {
  /** What the card asks (the model's `AskKind`): `qa` for a QA plan, `permission` for a worker's permission prompt, … */
  kind: AskKind;
  /** The card just arrived: it plays `card-enter` once. */
  entering: boolean;
  /** Its Question still takes an answer: the card glows in its kind's colour. */
  waits: boolean;
  /** Its `Card.Title`'s id, when something around the card is named by it too (a `Dialog` that holds the card); its own by default. */
  titleId?: string;
};

/** The card, named by its `Card.Title`. */
function CardRoot({ kind, entering, waits, titleId: givenTitleId, children, ...article }: CardProps) {
  const ownTitleId = useId();
  const titleId = givenTitleId ?? ownTitleId;
  const move = entering ? "enter" : waits ? kind : "still";
  return (
    <CardContext value={{ kind, titleId }}>
      <article {...article} aria-labelledby={titleId} className={card({ kind, move })}>
        {children}
      </article>
    </CardContext>
  );
}

export type CardHeadProps = {
  /** "Question 2 of 3 · demo-101", "QA · demo-105", "Permission · demo-101 · gh-101": its first word the kind's. */
  label: string;
  /** "asked 09:30", "ready 10:26"; on a MERGE? card the repository, "acme/demo" (R17). */
  time: string;
};

/** `.card-head`: the label and the time, both in the card's kind's colour. */
function CardHead({ label, time }: CardHeadProps) {
  const { kind } = useCard("Head");
  return (
    <div className={head({ kind })}>
      <span className="min-w-0 [overflow-wrap:anywhere]">{label}</span>
      <span>{time}</span>
    </div>
  );
}

export type CardStatusProps = {
  /** The state it names, its `data-status` hook: `waiting` after "I need to clarify" (issue #14). */
  status: "waiting";
  /** Its words: "waiting for you". */
  children: ReactNode;
};

/** Where an open Question stands with the user, under the head: a mono line in the attention tone (new in the app). */
function CardStatus({ status, children }: CardStatusProps) {
  useCard("Status");
  return (
    <p className={statusLine()} data-status={status}>
      {children}
    </p>
  );
}

/** `.card-title`: the question, which names the card; with `aside`, a control at the end of its line (the Plan card's "− Detail", board 5.3). */
function CardTitle({ children, aside }: { children: ReactNode; aside?: ReactNode }) {
  const { titleId } = useCard("Title");
  const title = (
    <h2 className="text-xl leading-tight font-semibold text-balance max-wide:text-lg" id={titleId}>
      {children}
    </h2>
  );
  return aside === undefined ? title : <div className="flex items-baseline justify-between gap-3">{title}{aside}</div>;
}

export type CardDraftProps = {
  /** `body` (default): text Jarvis drafted or the user wrote; `mono`: lines of files and folders (the clean-up card's). */
  face?: "body" | "mono";
  /** Its id, when a toggle names it (`aria-controls`). */
  id?: string;
  /** Hidden, not unmounted, while it has nothing to show and a toggle names it. */
  hidden?: boolean;
  children: ReactNode;
};

/** `.draft`: text Jarvis drafted (a confirm's comment) or the user's free answer, kept as written; in `mono`, a box of files. */
function CardDraft({ face = "body", id, hidden, children }: CardDraftProps) {
  return (
    <p className={draftBox({ face })} id={id} hidden={hidden}>
      {children}
    </p>
  );
}

/** `.draft` around drafted lines, one bullet each (board 4.2's "Done when"). */
function CardDraftList({ lines }: { lines: readonly string[] }) {
  return (
    <ul className={`${draftBox({ face: "body" })} m-0 flex list-disc flex-col gap-1 pl-7.5`}>
      {lines.map((line, index) => (
        // A line may repeat, so its place is part of its key.
        <li key={`${index}:${line}`}>{line}</li>
      ))}
    </ul>
  );
}

/** `.evidence`'s alignment: `start` (default), or `end` (board R.5's skip line, under the Skip at the row's end). */
const evidence = recipe({ base: textLine({ tone: "muted" }), variants: { align: { start: "", end: "text-right" } }, defaults: { align: "start" } });

/** `.evidence`: why Jarvis asks, in muted small text. */
function CardEvidence({ align = "start", children }: { align?: "start" | "end"; children: ReactNode }) {
  return <p className={evidence({ align })}>{children}</p>;
}

/** `.perm-decision`: what the user decided on a closed permission prompt, in the permission card's mono. */
function CardDecision({ children }: { children: ReactNode }) {
  return <p className="font-mono text-sm/[inherit] text-state-permission">{children}</p>;
}

/** A note's words: the text's colour, or the attention tone (the MERGE? card's "You are the only check."). */
const note = recipe({
  base: "text-sm/[inherit] [overflow-wrap:anywhere]",
  variants: { tone: { plain: "", attention: "text-attention" } },
  defaults: { tone: "plain" },
});

/** `.relay-note`: the note Jarvis wrote when it took the answer, or one quoting the user's (a long word breaks anywhere). */
function CardNote({ tone = "plain", children }: { tone?: "plain" | "attention"; children: ReactNode }) {
  return <p className={note({ tone })}>{children}</p>;
}

/** A failed step's reason under the card's title (board 5.14's FAILS: the Item is BLOCKED with its reason), in red. */
function CardReason({ children }: { children: ReactNode }) {
  return (
    <p data-part="fail-reason" className="font-mono text-sm text-danger [overflow-wrap:anywhere]">
      {children}
    </p>
  );
}

/**
 * The MERGE? card's size line (board 6.1): "5 files · +182 −12 · squash", muted mono. `spaced`: its parts apart with a
 * gap and no separator (board R.5's "Risk medium   Proposed: take over").
 */
const size = recipe({ base: "font-mono text-xs text-fg-muted", variants: { look: { line: "", spaced: "flex flex-wrap gap-x-2.5" } }, defaults: { look: "line" } });

function CardSize({ look = "line", children }: { look?: "line" | "spaced"; children: ReactNode }) {
  return <p className={size({ look })}>{children}</p>;
}

/** A row of links under the card's facts (board 6.1's Open the PR and See the diff), wrapping on a narrow card. */
function CardLinks({ children }: { children: ReactNode }) {
  return <div className="flex flex-wrap items-center gap-x-4">{children}</div>;
}

export type CardCommandProps = { "aria-label": string; children: ReactNode };

/**
 * `.perm-command`: what the user approves, whole: a wrapping, selectable code box that takes the
 * focus (`tabindex="0"`), so a keyboard user can scroll and select it. On a phone it is 16px, the Always field's size
 * (P3 D3, L4 B): one command reads at one size.
 */
function CardCommand({ children, ...props }: CardCommandProps) {
  return (
    <pre
      {...props}
      tabIndex={0}
      className={`m-0 border border-edge bg-surface-field p-3 font-mono text-sm leading-normal whitespace-pre-wrap text-fg select-text [overflow-wrap:anywhere] ${FOCUS_RING} max-wide:text-base`}
    >
      {children}
    </pre>
  );
}

/** `.opts`: the options, stacked. */
function CardOptions({ children }: { children: ReactNode }) {
  return <div className="flex flex-col gap-2">{children}</div>;
}

export type CardAnswerFormProps = Omit<ComponentProps<"form">, "className" | "style">;

/** `.answer-form`: the free answer's form, the field row and what goes under it, stacked. */
function CardAnswerForm(props: CardAnswerFormProps) {
  return <form {...props} className="flex flex-col gap-2" />;
}

/**
 * `.perm-actions`: Allow and Deny, at least 120px each; on the phone they share the row, each as wide as its words and
 * the room left shared out. The row wraps before a label does (parity M3: no board draws a two-line button), so a third
 * button that does not fit takes the next row. A choice card's "I need to clarify" sits in one too.
 */
function CardActions({ children, "data-part": part }: { children: ReactNode; "data-part"?: string }) {
  return (
    <div className="flex flex-wrap gap-3 *:min-w-30 max-wide:*:min-w-0 max-wide:*:flex-[1_1_auto]" data-part={part}>
      {children}
    </div>
  );
}

/**
 * A Review card's answers (board R.5's `.opt`): two abreast, three in one row (board R.6's draft answers), or stacked
 * under the phone's More answers.
 */
const answers = recipe({
  base: "gap-2",
  // `row` is a flex row, not three equal columns: each answer starts from its label's width and keeps it on one line
  // (R.6's `.btn` never wraps), so "Request changes" fits at the Review card's width at 1440.
  variants: { look: { pair: "grid grid-cols-2", row: "flex *:flex-1 *:basis-auto *:whitespace-nowrap", stack: "grid grid-cols-1" } },
  defaults: { look: "pair" },
});

/** `.opt`: a card's answers, `pair` two equal abreast (default), `row` in one row as wide as their labels, or `stack` one under the other. */
function CardAnswers({ look = "pair", children }: { look?: "pair" | "row" | "stack"; children: ReactNode }) {
  return <div className={answers({ look })}>{children}</div>;
}

/** A row whose last control sits at its end (board R.5's Skip for now and Skip), also when it is the only one. */
function CardSpread({ children }: { children: ReactNode }) {
  return <div className="flex flex-wrap items-center gap-3 *:last:ms-auto">{children}</div>;
}

/** A field of a card with a label over its words, a list or a sentence (the Plan card's six, board 5.2). */
function CardField({ label, children }: { label: string; children: ReactNode }) {
  const { kind } = useCard("Field");
  return (
    <div className="flex flex-col gap-1">
      <span data-part="field-label" className={fieldLabel({ kind })}>{label}</span>
      <div className="text-sm leading-normal [overflow-wrap:anywhere]">{children}</div>
    </div>
  );
}

/** `small`: 12px, a line apart by less, so a list of PRs keeps each on one line (board R.7's rows). */
const monoLines = recipe({
  base: "flex flex-col font-mono [overflow-wrap:anywhere]",
  variants: { size: { regular: "gap-1 text-sm max-wide:text-sm/[inherit]", small: "gap-0.5 text-xs" } },
  defaults: { size: "regular" },
});

/** Lines of evidence inside a field (board 5.6's Evidence: a file and line, a command and its output): mono, a line each, no box. */
function CardMonoLines({ lines, size = "regular", "data-part": part }: { lines: readonly string[]; size?: "regular" | "small"; "data-part"?: string }) {
  return (
    <div data-part={part} className={monoLines({ size })}>
      {lines.map((line, index) => (
        // A line may repeat, so its place is part of its key.
        <span key={`${index}:${line}`}>{line}</span>
      ))}
    </div>
  );
}

/** A bulleted list inside a field: one `li` for each line. */
function CardList({ children }: { children: ReactNode }) {
  return <ul className="m-0 flex list-disc flex-col gap-0.5 pl-4.5">{children}</ul>;
}

export type CardStripProps = {
  /** `doubt` (solid, the gold tint) or `missing` (dashed, the dark fill: "no review"). */
  look: "doubt" | "missing";
  /** "Reviewer doubts · 1 point", "No review · no second opinion". */
  label: string;
  children: ReactNode;
};

/** A strip under a card's fields: a label over one or more lines (the Plan card's reviewer doubt and its no-review strip, both gold). */
function CardStrip({ look, label, children }: CardStripProps) {
  useCard("Strip");
  return (
    <div className={strip({ look })} data-part="strip" data-look={look}>
      <span className={stripLabel()}>{label}</span>
      <div className={stripText()}>{children}</div>
    </div>
  );
}

/**
 * `Card.Box`: a boxed part of a gold card in its attention edge, where the card asks for one more thing (the permission
 * card's Always field, board P2-B option B). A card's own frame stays; the box is the inner one.
 */
function CardBox({ children, ...group }: Omit<ComponentProps<"div">, "className" | "style" | "role" | "aria-label"> & { "aria-label": string }) {
  useCard("Box");
  return (
    <div role="group" {...group} className="flex flex-col gap-1.5 border border-attention px-2.5 py-2">
      {children}
    </div>
  );
}

/** The card's foot: a rule in the kind's edge, then a line of words and its fold at the line's end. */
function CardFoot({ children }: { children: ReactNode }) {
  const { kind } = useCard("Foot");
  return <div className={foot({ kind })}>{children}</div>;
}

export type CardFoldProps = {
  /** Whether the part it opens is open. */
  expanded: boolean;
  /** The id of the part it opens and folds. */
  controls: string;
  onToggle(): void;
  /** Its words, which say what a press does: "+ Detail", "− Detail". */
  children: ReactNode;
};

/** A card's own fold: the words alone, in the kind's ink, named by them. */
function CardFold({ expanded, controls, onToggle, children }: CardFoldProps) {
  const { kind } = useCard("Fold");
  return (
    <button type="button" aria-expanded={expanded} aria-controls={controls} className={fold({ kind })} onClick={onToggle}>
      {children}
    </button>
  );
}

export type CardSectionProps = { label: string; id?: string; children: ReactNode };

/** A section under a rule, named by its label (the Plan card's detail, board 5.3). */
function CardSection({ label, id, children }: CardSectionProps) {
  const { kind } = useCard("Section");
  const labelId = useId();
  return (
    <section id={id} aria-labelledby={labelId} className={rule({ kind })}>
      <span id={labelId} className={fieldLabel({ kind })}>
        {label}
      </span>
      {children}
    </section>
  );
}

/** `around`: a rule under it too, so the part reads as one fixed set (board R.7's rows a Confirm approves). */
const ruledEdges = recipe({ base: "", variants: { look: { above: "", around: "border-b pb-2" } }, defaults: { look: "above" } });

/** What follows a step of the card under the kind's rule, with no label: board 5.7's ways on after Approve. */
function CardRuled({ look = "above", children }: { look?: "above" | "around"; children: ReactNode }) {
  const { kind } = useCard("Ruled");
  return <div className={`${rule({ kind })} ${ruledEdges({ look })}`}>{children}</div>;
}

/** A section's lines: each a term in the mono face and its words; on a phone the words go under their term. */
/**
 * Board R.6's fork card: the draft box holding more than words, a line and the field that edits the summary under it.
 * `Card.Draft` is a paragraph and holds no field.
 */
function CardDraftBox({ children }: { children: ReactNode }) {
  return <div className={`${draftBox({ face: "body" })} flex flex-col gap-2 whitespace-normal`}>{children}</div>;
}

export type CardThreadProps = {
  /** "runner/exec.rs:88": the file and line it comments on. */
  place: string;
  /** A chip after the place (board R.6's Blocks); none for a thread that does not block. */
  mark?: ReactNode;
  /** Its controls at the row's end (board R.6's Edit and Drop). */
  actions?: ReactNode;
  /** Its words, or the field that edits them. */
  children: ReactNode;
};

/** Board R.6's draft thread: its place in cyan mono, its mark and its controls on one row, its words under them, in the draft box. */
function CardThread({ place, mark, actions, children }: CardThreadProps) {
  return (
    <div data-part="draft-thread" className={`${draftBox({ face: "body" })} flex flex-col gap-1`}>
      <div className="flex flex-wrap items-center gap-2 whitespace-normal">
        <span className="font-mono text-xs text-accent [overflow-wrap:anywhere]">{place}</span>
        {mark}
        <span className="ml-auto flex gap-1.5">{actions}</span>
      </div>
      {children}
    </div>
  );
}

function CardPairs({ lines }: { lines: readonly (readonly [string, string])[] }) {
  return (
    <dl className="m-0 grid grid-cols-[minmax(0,12rem)_minmax(0,1fr)] gap-x-3 gap-y-1 text-sm max-wide:grid-cols-1 max-wide:gap-y-0">
      {lines.map(([term, words], index) => (
        // A line is its place: two lines may name the same file.
        <Fragment key={index}>
          <dt className="font-mono text-xs [overflow-wrap:anywhere] max-wide:mt-1.5">{term}</dt>
          <dd className="m-0 [overflow-wrap:anywhere]">{words}</dd>
        </Fragment>
      ))}
    </dl>
  );
}

/**
 * A Question's card: `Card.Head`, `Card.Status` while it waits, `Card.Title`, then its body from the parts: `Card.Draft`,
 * `Card.Options`, `Card.Evidence`, `Card.AnswerForm`, `Card.Note`, a MERGE? card's `Card.Size` and `Card.Links`, and a permission prompt's
 * `Card.Command`, `Card.Actions` and `Card.Decision`, and a Plan card's `Card.Field` (with `Card.List`), `Card.Strip`,
 * `Card.Foot` with its `Card.Fold`, a gold `Card.Box` for one more thing the card asks, and the detail's `Card.Section` of `Card.Pairs` (boards 5.2, 5.3 and 5.9).
 */
export const Card = Object.assign(CardRoot, {
  Reason: CardReason,
  Head: CardHead,
  Status: CardStatus,
  Title: CardTitle,
  Draft: CardDraft,
  DraftList: CardDraftList,
  Options: CardOptions,
  Evidence: CardEvidence,
  AnswerForm: CardAnswerForm,
  Note: CardNote,
  Size: CardSize,
  Links: CardLinks,
  Decision: CardDecision,
  Command: CardCommand,
  Actions: CardActions,
  Answers: CardAnswers,
  Spread: CardSpread,
  Field: CardField,
  List: CardList,
  MonoLines: CardMonoLines,
  Strip: CardStrip,
  Box: CardBox,
  Foot: CardFoot,
  Fold: CardFold,
  Section: CardSection,
  Ruled: CardRuled,
  Pairs: CardPairs,
  Thread: CardThread,
  DraftBox: CardDraftBox,
});
