import type { ComponentProps } from "react";
import { outcomeWord } from "../../model/batchReport";
import type { SetupChip } from "../../model/setupCard";
import type { ReportOutcome } from "../../protocol/generated/ReportOutcome";
import { chipBox } from "./chipBox";
import { recipe } from "./recipe";

type SpanProps = Omit<ComponentProps<"span">, "className" | "style">;

export type MonoChipProps = SpanProps & {
  /** `attention` marks what the viewer should check: a guessed value. */
  tone?: "plain" | "attention";
};

/**
 * `.chip` and `.chip.gold`: one short fact of a resolved workflow on the
 * start screen ("squash", "default", "confirm chase.via"), in the attachment chip's bordered
 * box (`chipBox`). One of three chip shapes (Ruling 6a).
 */
function MonoChipRoot({ tone = "plain", ...span }: MonoChipProps) {
  return <span {...span} className={chipBox({ look: tone === "attention" ? "attention" : "line" })} />;
}

const OWNER_LOOKS = {
  danger: "owner-danger",
  progress: "owner-progress",
  attention: "owner-attention",
} as const;

export type MonoChipOwnerProps = SpanProps & {
  /** The move's tone (board 0.1): Jarvis, a reviewer or CI at work `progress` (cyan), Jarvis stuck `danger`, the user's `attention`. */
  tone: keyof typeof OWNER_LOOKS;
};

/**
 * The owner of a PR's next move (board 6.4: JARVIS, REVIEWER, CI, YOU): the same square box at its line's height,
 * the word in the move's colour on the board's cyan-dim edge (Ruling 2-R28). It is no touch target.
 */
function MonoChipOwner({ tone, ...span }: MonoChipOwnerProps) {
  return <span {...span} className={chipBox({ look: OWNER_LOOKS[tone], size: "inline" })} />;
}

/**
 * A done Item's word in a head row (board 6.2's `.chip.ok`: "Merged" at the history head's right): the square box in
 * the success colour, edge and word, at its line's height. It is no touch target.
 */
function MonoChipDone(span: SpanProps) {
  return <span {...span} className={chipBox({ look: "success", size: "inline" })} />;
}

/**
 * Where a setup row's value comes from, by its words (`SetupChip`): its look in `chipBox` (board 3.5). Gold for what
 * the user proposed to check, must fill or set here (board 3.11; Decision D9 U2 A, so cyan stays free for a later
 * MY DEFAULT); muted for the default and an optional row left empty, which asks nothing (D9 U4 B).
 */
const SOURCE_LOOKS = {
  found: "source-success",
  proposed: "source-attention",
  "needs you": "source-attention",
  "set this or leave it": "source-muted",
  default: "source-muted",
  "my default": "source-accent",
  // REPO FILE (user-flow P4, D18): a value from the repository's flow file, in a file as FOUND is.
  "repo file": "source-success",
  "set here": "source-attention",
} as const satisfies Record<SetupChip, string>;

export type MonoChipSourceProps = Omit<SpanProps, "children"> & {
  /** Where the value comes from: its colour, and `data-source`. */
  source: SetupChip;
  /** Its words: "Found · package-lock.json", "Proposed" (`chipWords`). */
  children: string;
};

/**
 * Where a setup row's value comes from (board 3.5's chips: FOUND, PROPOSED, DEFAULT, SET HERE, "set this or leave
 * it", and NEEDS YOU for Checks with no tests): the square box at its line's height, its edge and words in the
 * source's colour, in capitals. It is no touch target. `data-part="source"` and `data-source` name it for a spec.
 */
function MonoChipSource({ source, ...span }: MonoChipSourceProps) {
  return <span data-part="source" data-source={source} {...span} className={chipBox({ look: SOURCE_LOOKS[source], size: "inline" })} />;
}

/**
 * A word that says what a name waits for, beside the name in the run line (D4, board 0.1: never colour alone): the
 * gold `SETUP?` of a repository whose Setup the user must answer. The square box, inline in the line of words, edge and
 * word in the attention colour, in capitals. It is no touch target. `data-part="waits"` names it for a spec.
 */
function MonoChipWaits(span: SpanProps) {
  return <span data-part="waits" {...span} className={chipBox({ look: "source-attention", size: "text" })} />;
}

/**
 * A short fact in the plain chip at its line's height, no touch target (board 4.4's fixed Feature flow chip, D11; its
 * model and machine when they cannot change).
 */
function MonoChipFact(span: SpanProps) {
  return <span {...span} className={chipBox({ look: "line", size: "inline" })} />;
}

/**
 * A neutral tag at its line's height, no touch target: a repository or a batch an Item belongs to (board 4.1's
 * "ACME/DEMO", board 5.16's batch of a held Item, the Item panel's chips of boards 4.5 and 5.14). In capitals and muted,
 * as the card heads' tags (parity U8); a fact the user reads as written (a flow, a model) is `Fact`.
 */
function MonoChipTag(span: SpanProps) {
  return <span {...span} className={chipBox({ look: "tag", size: "inline" })} />;
}

export type MonoChipOutcomeProps = Omit<SpanProps, "children"> & {
  /** What the Item came to: its colour and its word. */
  outcome: ReportOutcome;
};

/**
 * The look of each outcome. A review round's follow board R.0 (colour says who acts): an approval and a take over end
 * at MERGE?, green; a change request waits on the author, cyan; a comment is nobody's move, muted.
 */
const OUTCOME_LOOKS = {
  merged: "outcome-merged",
  skipped: "outcome-skipped",
  blocked: "outcome-blocked",
  closed: "outcome-closed",
  noPr: "outcome-noPr",
  approved: "outcome-merged",
  changesAsked: "outcome-others",
  commented: "outcome-skipped",
  takenOver: "outcome-merged",
} as const satisfies Record<ReportOutcome, string>;

/**
 * What an Item of a batch came to, in its report's row (board 6.3's `.chip.ok` and `.chip.n`): MERGED green, SKIPPED
 * muted, BLOCKED red, CLOSED muted (someone else closed its issue, Ruling R41), NO PR green (done without a PR: a result
 * that is not code, issue #90), in capitals at its line's height. It is no touch target. `data-outcome` names it for a spec.
 */
function MonoChipOutcome({ outcome, ...span }: MonoChipOutcomeProps) {
  return (
    <span data-outcome={outcome} {...span} className={chipBox({ look: OUTCOME_LOOKS[outcome], size: "inline" })}>
      {outcomeWord(outcome)}
    </span>
  );
}

/** Board R.6's Blocks: a deep review's draft thread whose finding blocks, in the risk's orange. No touch target. */
function MonoChipBlocks(span: Omit<SpanProps, "children">) {
  return (
    <span {...span} className={chipBox({ look: "blocks", size: "inline" })}>
      Blocks
    </span>
  );
}

const STATE_LOOKS = { danger: "outcome-blocked", attention: "source-attention", success: "source-success" } as const;

/**
 * A state beside its name in a list (board 0.1's chip: mono capitals; parity M4): `danger` a machine that is gone,
 * `attention` one the user must tick or a device the user confirmed, `success` what holds by itself (board 7.4:
 * Tailscale found, a device paired by itself). No touch target.
 */
function MonoChipState({ tone, ...span }: SpanProps & { tone: keyof typeof STATE_LOOKS }) {
  return <span {...span} className={chipBox({ look: STATE_LOOKS[tone], size: "inline" })} />;
}

/** Board 3.6's cyan `This repo` badge: a step holds a value set at this layer (`data-part="this-repo"`). No touch target. */
function MonoChipHere(span: SpanProps) {
  return <span data-part="this-repo" {...span} className={chipBox({ look: "here", size: "inline" })} />;
}

/** Board 3.6's violet `Yours` chip: the user's own step. No touch target. */
function MonoChipOwn(span: SpanProps) {
  return <span data-part="yours" {...span} className={chipBox({ look: "own", size: "inline" })} />;
}

/** Who acts on a desk row's words (board R.0): you, Jarvis, another person or CI, done, nobody yet, a problem. */
export type MonoChipWordLook = "review" | "merge" | "working" | "others" | "merged" | "idle" | "blocked";

/**
 * Board R.0's desk row words (the Review desk, Task 14): the colour says who acts, as on a cell; a row's word does not
 * move. Its own recipe: the chip box's field ground would cover the tints of REVIEW? and MERGE?.
 */
const wordBox = recipe({
  base: "inline-block max-w-full border px-1.5 py-0.5 font-mono text-xs tracking-wider whitespace-nowrap uppercase",
  variants: {
    look: {
      review: "border-state-review bg-state-review-tint text-state-review",
      merge: "border-state-merge bg-state-merge-tint text-state-merge",
      working: "border-state-working bg-transparent text-state-working",
      others: "border-state-others-ring bg-transparent text-state-working",
      merged: "border-state-merge-edge bg-transparent text-state-merged",
      idle: "border-edge bg-transparent text-fg-muted",
      blocked: "border-state-blocked bg-transparent text-state-blocked",
    } satisfies Record<MonoChipWordLook, string>,
  },
  defaults: { look: "idle" },
});

export type MonoChipWordProps = Omit<SpanProps, "children"> & {
  /** Who acts (board R.0): its edge and words. */
  look: MonoChipWordLook;
  word: string;
  /** The second word after " · "; on a word nobody acts on yet, in the accent (board R.0's TODO · READING: Jarvis reads). */
  sub?: string | null;
};

/**
 * A desk row's state words (board R.0's `.wd`): the cell's word and second word in a square box at its line's height,
 * edge and words in the colour of who acts. It is no touch target and does not move: the row's card breathes, not it.
 */
function MonoChipWord({ look, word, sub = null, ...span }: MonoChipWordProps) {
  return (
    <span data-part="desk-word" data-look={look} {...span} className={wordBox({ look })}>
      {word}
      {sub === null ? null : (
        <>
          {" · "}
          <span className={look === "idle" ? "text-accent" : undefined}>{sub}</span>
        </>
      )}
    </span>
  );
}

export const MonoChip = Object.assign(MonoChipRoot, { Here: MonoChipHere, Own: MonoChipOwn, Owner: MonoChipOwner, State: MonoChipState, Done: MonoChipDone, Source: MonoChipSource, Waits: MonoChipWaits, Fact: MonoChipFact, Tag: MonoChipTag, Outcome: MonoChipOutcome, Blocks: MonoChipBlocks, Word: MonoChipWord });
