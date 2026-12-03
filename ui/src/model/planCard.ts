/*
 * The Plan card (user-flow spec §5.5 PLAN, boards 5.2, 5.3 and 5.9; per flow, boards 5.4 and 5.5, user-flow P4 D8): a
 * `plan` Question as the words the card shows. The engine owns the card's content (`domain::plan_card`); this file reads
 * it for the HUD: the head (the Item and its flow) and its facts, the fields the engine sends in its order (`fields`, the
 * Item's flow's Plan step: Feature's six, Quick fix's Done when first, Risks and Steps when a flow lists them; lists as
 * lists, a missing one "none", board 5.4) with the word count against the engine's `wordLimit` (Task 9), the "You decide" points with the answer each default is, the
 * reviewer's strip and footer, the agent's detail in board 5.3's order, and the other plans of the batch that change the
 * same files (issue #94, `overlap`). What the user picks is a list of indices,
 * one per point (`defaultPicks`, `planChoice`); the answer goes out as the `planAnswer` doc `inboxPlanAnswer` writes.
 */
import type { PlanCard as WireCard } from "../protocol/generated/PlanCard";
import type { FlowView } from "../protocol/generated/FlowView";
import { DELETED_FLOW } from "./flowChoice";
import { isBuiltInFlow } from "./flowLayers";
import type { PlanField as FieldKey } from "../protocol/generated/PlanField";
import type { PlanDetail } from "../protocol/generated/PlanDetail";
import type { PlanReview } from "../protocol/generated/PlanReview";
import { ASK_WORDS } from "./ask";
import { questionSubject } from "./questionColumn";
import type { QuestionDoc, StoredItem } from "./types";

/** A `plan` Question with its key. */
export type PlanQuestion = Extract<QuestionDoc, { kind: "plan" }>;

/** What a field the planner left out says (board 5.4's FAILS). */
export const NOT_GIVEN = "none";

/** One field of the card: its label and its body, a sentence, a list, or the place of the "You decide" points. */
export type PlanField = { label: string; body: { kind: "text"; text: string } | { kind: "list"; lines: string[] } | { kind: "decide" } };

/**
 * The name of the Item's flow for the card's head: `flow`'s, or "deleted flow" for a user flow the snapshot no longer
 * holds (Task 16 M-5); Feature's for an Item before its proposal.
 */
export function planFlowName(flow: Pick<FlowView, "name"> | null, id: string = "feature"): string {
  return flow?.name ?? (isBuiltInFlow(id) ? "Feature" : DELETED_FLOW);
}

/** One answer of a "You decide" point, and whether Approve takes it when the user picks none. */
export type PlanAnswerView = { text: string; isDefault: boolean };

/** One "You decide" point. */
export type PlanDecide = { question: string; answers: PlanAnswerView[] };

/**
 * The reviewer's strip (board 5.9, D1 L2 B): a doubt (`doubt`, solid gold) or no review (`missing`, a dashed gold edge
 * on the dark fill: something is missing), its label and its lines. Both stay gold: the user acts.
 */
export type PlanStrip = { look: "doubt" | "missing"; label: string; lines: string[] };

/** One section of the agent's detail (board 5.3): its label and its (label, text) lines. */
export type PlanDetailSection = { label: string; lines: [string, string][] };

export type PlanCardView = {
  /** "PLAN · #102 · flow Feature": the kind's word, the Item's number and its flow (boards 5.4, 5.5). */
  head: string;
  /** "5 files · risk low": what the plan says of its size; none when it says nothing. */
  facts: string | null;
  title: string;
  fields: PlanField[];
  decide: PlanDecide[];
  strip: PlanStrip | null;
  /**
   * "Reviewer: approve, 1 minor point · 96 words" (`words`), and "over the limit of about 57" (`over`) only when the
   * plan has more words than its flow's limit (Ruling R11).
   */
  footer: { words: string; over: string | null };
  /** The sections behind "+ Detail", none empty; an empty list means no "+ Detail". */
  detail: PlanDetailSection[];
  /** The other plans of the batch that change the same files (issue #94); none when no other plan does. */
  overlap: PlanOverlapView | null;
};

/**
 * Issue #94: the strip of a plan whose files another plan of the batch changes too ("Also changed by #16"), a line per
 * file, and the words of the Run after button.
 */
export type PlanOverlapView = { label: string; lines: string[]; runAfter: string };

/** The Items' names as one phrase: "#16", "#16 and #17", "#16, #17 and #18". */
function namesOf(names: readonly string[]): string {
  return names.length <= 1 ? (names[0] ?? "") : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
}

function overlap(card: WireCard): PlanOverlapView | null {
  if (card.overlaps.length === 0) {
    return null;
  }
  const names = namesOf(card.overlaps.map((each) => each.name));
  return {
    label: `Also changed by ${names}`,
    lines: card.overlaps.flatMap((each) => each.files.map((file) => `Also changed by ${each.name}: ${file}`)),
    runAfter: `Run after ${names}`,
  };
}

const plural = (count: number, one: string, many = `${one}s`) => `${count} ${count === 1 ? one : many}`;

/** A sentence field: the text, or "not given". */
function textField(label: string, text: string): PlanField {
  return { label, body: { kind: "text", text: text.trim() || NOT_GIVEN } };
}

/** A list field: its non-blank lines, or "not given". */
function listField(label: string, lines: readonly string[]): PlanField {
  const shown = lines.map((line) => line.trim()).filter(Boolean);
  return shown.length > 0 ? { label, body: { kind: "list", lines: shown } } : textField(label, "");
}

function facts(card: WireCard): string | null {
  const parts = [card.files === null ? null : plural(card.files, "file"), card.risk === null ? null : `risk ${card.risk}`].filter((part) => part !== null);
  return parts.length > 0 ? parts.join(" · ") : null;
}

function strip(review: PlanReview): PlanStrip | null {
  switch (review.kind) {
    case "approve":
      return null;
    case "doubt":
      return { look: "doubt", label: `Reviewer doubts · ${plural(review.points.length, "point")}`, lines: review.points };
    case "noReview":
      return { look: "missing", label: "No review · no second opinion", lines: [`${review.reason.trim() === "" ? NO_REASON : sentence(review.reason)} ${DECIDE_ALONE}`] };
  }
}

/** What the "no review" strip says after the engine's reason (board 5.9, the D13 drawing). */
const DECIDE_ALONE = "You decide alone.";

/** What the "no review" strip says when the engine gave no reason (D1, P2's gap). */
const NO_REASON = "The reviewer gave no reason.";

/** The engine's reason as a sentence: a capital first letter and an end mark ("the reviewer failed twice" reads "The reviewer failed twice."). */
function sentence(reason: string): string {
  const text = reason.trim();
  const capital = text.charAt(0).toUpperCase() + text.slice(1);
  return /[.!?]$/.test(capital) ? capital : `${capital}.`;
}

function footer(card: WireCard, limit: number): PlanCardView["footer"] {
  const { review, words } = card;
  const verdict =
    review.kind === "approve"
      ? review.minor > 0
        ? `approve, ${plural(review.minor, "minor point")}`
        : "approve"
      : review.kind === "doubt"
        ? `doubts, ${plural(review.points.length, "point")}`
        : "none";
  return { words: `Reviewer: ${verdict} · ${plural(words, "word")}`, over: words > limit ? `over the limit of about ${limit}` : null };
}

/** The sections of board 5.3, in its order, and the plan's claims after Risks (issue #92: not on the board). */
const DETAIL_SECTIONS: readonly (readonly [string, keyof PlanDetail])[] = [
  ["Code map", "codeMap"],
  ["Steps", "steps"],
  ["Tests", "tests"],
  ["Always / never", "alwaysNever"],
  ["Risks", "risks"],
  // Issue #92: each claim the approach depends on, `measured` or `assumed`.
  ["Claims", "claims"],
  ["Rejected", "rejected"],
  ["Reviewer findings", "findings"],
];

/** A detail section's lines as a field's list: "label: text" each. */
function pairsField(label: string, lines: readonly (readonly [string, string])[]): PlanField {
  return listField(label, lines.map(([lead, text]) => (lead.trim() === "" ? text : `${lead}: ${text}`)));
}

/** Each field a Plan step may tick, as the card shows it (board 5.4's eight). */
const FIELDS: Readonly<Record<FieldKey, (card: WireCard) => PlanField>> = {
  outcome: (card) => textField("Outcome", card.outcome),
  approach: (card) => textField("Approach", card.approach),
  changes: (card) => listField("Changes", card.changes),
  notDoing: (card) => listField("Not doing", card.notDoing),
  doneWhen: (card) => listField("Done when", card.doneWhen),
  youDecide: () => ({ label: "You decide", body: { kind: "decide" } }),
  risks: (card) => pairsField("Risks", card.detail.risks),
  steps: (card) => pairsField("Steps", card.detail.steps),
};

/**
 * The card of one `plan` Question; `item` is the Item it is about, and `flowName` its flow's, for the head. The fields
 * and the word limit are the engine's (`card.fields`, `card.wordLimit`, Task 9: the Item's copy of its flow). Risks and
 * Steps shown as fields leave the detail. An open point the engine asked shows under You decide even where the flow does
 * not list it: its answer is the user's.
 */
export function planCard(question: PlanQuestion, item: Pick<StoredItem, "n" | "repo"> | undefined, flowName = "Feature"): PlanCardView {
  const { card } = question;
  const fields = card.fields.map((key) => FIELDS[key](card));
  if (card.decide.length > 0 && !card.fields.includes("youDecide")) {
    fields.push(FIELDS.youDecide(card));
  }
  const asFields = new Set<string>(card.fields);
  return {
    head: `${ASK_WORDS.plan} · ${item ? `#${item.n}` : (question.item ?? questionSubject(question))} · flow ${flowName}`,
    facts: facts(card),
    title: card.title,
    fields,
    decide: card.decide.map((point) => ({
      question: point.question,
      answers: point.answers.map((text, index) => ({ text, isDefault: index === point.default })),
    })),
    strip: strip(card.review),
    footer: footer(card, card.wordLimit),
    detail: DETAIL_SECTIONS.flatMap(([label, key]) => (card.detail[key].length > 0 && !asFields.has(key) ? [{ label, lines: card.detail[key] }] : [])),
    overlap: overlap(card),
  };
}

/** The picks Approve takes when the user changes none: each point's default. */
export function defaultPicks(card: Pick<WireCard, "decide">): number[] {
  return card.decide.map((point) => point.default);
}

/**
 * The picks a card shows and sends: `picked`, the ones the user made, when they fit the card (one for each point, each
 * an answer of it), else each point's default. A pick kept for an earlier asking of the same id may not fit.
 */
export function picksFor(card: Pick<WireCard, "decide">, picked: readonly number[] | null): number[] {
  const fits = picked !== null && picked.length === card.decide.length && card.decide.every((point, at) => Number.isInteger(picked[at]) && picked[at]! >= 0 && picked[at]! < point.answers.length);
  return fits ? [...picked] : defaultPicks(card);
}

/** `picks` with point `point` picked to answer `answer`; a point or an answer the card does not have changes nothing. */
export function planChoice(card: Pick<WireCard, "decide">, picks: readonly number[], point: number, answer: number): number[] {
  const answers = card.decide[point]?.answers.length ?? 0;
  return point < 0 || point >= picks.length || answer < 0 || answer >= answers ? [...picks] : picks.with(point, answer);
}
