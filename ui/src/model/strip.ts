/*
 * The step strip (user-flow P2 Task 14, board 5.14, spec §6.2): an Item's flow as one mark per step of its flow (a
 * Research or Brainstorm Item's own list, an own step's mark `7a` among them: user-flow P4, D6, D14), and the box under
 * it with the current step's agent, model and effort, machine and time, and whether that session runs above the limit (issue #107). The engine records each step's mark and number
 * (`domain::step_strip`, the snapshot's `strips`); the HUD shows what it sent and derives none; an own step's name is
 * its flow's (`OwnNames`). This file is the one home of the step map (a step's number and its name) and of the words a
 * screen reader says for a mark.
 */
import type { BuiltInStep } from "../protocol/generated/BuiltInStep";
import type { FlowKind } from "../protocol/generated/FlowKind";
import type { Mark } from "../protocol/generated/Mark";
import type { StepStrip } from "../protocol/generated/StepStrip";

/** A step's number as spec §6.2 numbers it (`4b` is the design proposals) and its name in the table's words. */
export type StepWords = { number: string; name: string };

/** Spec §6.2's steps, in the flow's order. */
export const STEPS: Record<BuiltInStep, StepWords> = {
  issue: { number: "1", name: "Read or create the issue" },
  rate: { number: "2", name: "Rate and ask" },
  start: { number: "3", name: "Start" },
  claim: { number: "4", name: "Claim on the board" },
  design: { number: "4b", name: "Design proposals" },
  plan: { number: "5", name: "Plan" },
  workspace: { number: "6", name: "Set up the workspace" },
  implement: { number: "7", name: "Implement, tests first" },
  checks: { number: "8", name: "Checks" },
  review: { number: "9", name: "Review" },
  qa: { number: "10", name: "Manual QA" },
  publish: { number: "11", name: "Open the PR" },
  follow: { number: "12", name: "Follow CI and reviews" },
  merge: { number: "13", name: "Merge" },
  afterMerge: { number: "14", name: "After the merge" },
  investigate: { number: "R1", name: "Investigate" },
  report: { number: "R2", name: "Report" },
  questions: { number: "B1", name: "Questions" },
  approaches: { number: "B2", name: "Approaches" },
  shortDesign: { number: "B3", name: "A short design" },
  quickRead: { number: "V1", name: "Quick read" },
  sendReview: { number: "V2", name: "Send review" },
  cleanUp: { number: "15", name: "Clean up" },
};

/** The board's legend: the five marks it draws, in its order. A failed step shows `failed` after them (board 5.14's FAILS note). */
const LEGEND: readonly Mark[] = ["done", "current", "yours", "skipped", "next"];

/** A legend entry: a mark, or `own`, the user's own step (Ruling R45: violet while it waits). */
export type LegendKey = Mark | "own";

/**
 * What a mark or a legend entry says in words: its mark's word, but `yours` "needs you" (Ruling R51: "yours" is the own
 * step's word), `asks` "will ask" (Ruling R46) and `own` "your step" (R45).
 */
export function markWord(key: LegendKey): string {
  return key === "yours" ? "needs you" : key === "asks" ? "will ask" : key === "own" ? "your step" : key;
}

/** One mark of the strip. */
export type StripMarkView = {
  step: string;
  /** `1` … `15`, `4b`, `R1`, `7a`: the engine's number for it in the Item's flow. */
  number: string;
  name: string;
  mark: Mark;
  /** Whether it is one of the user's own steps (its key is no built-in step's): violet while it waits (Ruling R45). */
  own: boolean;
  /** What assistive technology reads, with the state word last: "step 7 Implement, tests first current". */
  label: string;
};

/** The box under the marks. */
export type StripBox = {
  /** "Step 7 · Implement, tests first". */
  heading: string;
  /** "gh-12 · sonnet · WSL Ubuntu · 14 min on this step": a part the engine does not know is left out. */
  facts: string;
  /** The mark of the current step: the box is edged in its tone. */
  mark: "current" | "yours" | "failed";
  /** Whether the session on the step runs within the limit or above it (issue #107: the engine's `aboveLimit`). */
  limit: "within" | "above";
};

export type StripView = {
  marks: StripMarkView[];
  legend: LegendKey[];
  current: StripBox | null;
};

const MINUTE_MS = 60_000;

/** The box's marks: a step the Item is on, waiting on the user or failed. */
const BOX_MARKS: readonly Mark[] = ["current", "yours", "failed"];

/** Each own step's name by its id (`o1` → "Audit"), from the Item's flow. */
export type OwnNames = ReadonlyMap<string, string>;

const NO_OWN_NAMES: OwnNames = new Map();

/**
 * Board R.9's names of the Review request flow's steps. The built-in steps are shared with the code flows, but here they
 * do less (no issue, no new PR, a follow that only watches), so the code flow's names would say what this flow never does.
 */
const REVIEW_NAMES: Partial<Record<BuiltInStep, string>> = {
  issue: "Issue",
  workspace: "Workspace",
  implement: "Implement",
  publish: "Publish",
  follow: "Follow CI",
};

/** A built-in step's name in a flow of `kind`: the Review request flow's own (board R.9), else the step's (`STEPS`). */
export function stepName(kind: FlowKind, step: BuiltInStep): string {
  return (kind === "reviewRequest" ? REVIEW_NAMES[step] : undefined) ?? STEPS[step].name;
}

/** A step's name in a flow of `kind`: the built-in step's (`stepName`), the flow's for an own step ("Your step" when the flow has it no more). */
function nameOf(key: string, own: OwnNames, kind: FlowKind): string {
  return Object.hasOwn(STEPS, key) ? stepName(kind, key as BuiltInStep) : (own.get(key) ?? "Your step");
}

/**
 * One Item's strip as the panel shows it, `now` the clock at the snapshot (the minutes on the step), `own` its flow's own
 * steps' names, `kind` its flow's kind (the Review request flow names its steps as board R.9 does).
 */
export function stripView(strip: StepStrip, now: number, own: OwnNames = NO_OWN_NAMES, kind: FlowKind = "code"): StripView {
  const marks = strip.marks.map(({ key: step, number, mark }) => {
    const name = nameOf(step, own, kind);
    return { step, number, name, mark, own: !Object.hasOwn(STEPS, step), label: `step ${number} ${name} ${markWord(mark)}` };
  });
  const { current } = strip;
  const shown = current ? marks.find(({ step }) => step === current.step) : undefined;
  const mark = shown?.mark;
  return {
    marks,
    legend: [
      ...LEGEND,
      ...(strip.marks.some(({ mark: each }) => each === "failed") ? (["failed"] as const) : []),
      ...(strip.marks.some(({ mark: each }) => each === "asks") ? (["asks"] as const) : []),
      ...(marks.some((each) => each.own) ? (["own"] as const) : []),
    ],
    current: current
      ? {
          heading: `Step ${shown?.number ?? STEPS[current.step].number} · ${shown?.name ?? stepName(kind, current.step)}`,
          facts: [current.agent, current.model, current.machine, `${Math.max(0, Math.floor((now - Date.parse(current.since)) / MINUTE_MS))} min on this step`].filter((part) => part !== null).join(" · "),
          mark: mark !== undefined && BOX_MARKS.includes(mark) ? (mark as StripBox["mark"]) : "current",
          limit: current.aboveLimit === true ? "above" : "within",
        }
      : null,
  };
}
