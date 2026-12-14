/* An Item's hive cell, and the order of the hive. */
import type { Class } from "../protocol/generated/Class";
import type { ItemId } from "../protocol/generated/ItemId";
import type { ItemNumber } from "../protocol/generated/ItemNumber";
import type { WorkerState } from "../protocol/generated/WorkerState";
import { cellGroup, cellState, isKnownClass, phoneWord, type CellFacts, type CellState, type CellWord } from "./cell";
import { type Tone, type HudItem, type GateWords, type StoredQuestion, awaitsAnswer } from "./types";
import { repoAndNumber, itemId } from "./items";
import { type PrMove, gateWordsOf, prMoveOf, gateLabel } from "./prMove";
import { LOOSE, type ChipValue } from "./batches";
import { jarvisActs } from "./step";

/** What line 2 of a cell shows: the Item's short name, its PR, its Worker's port, or the token the HUD does not know. */
type Line2 = "pr" | "repo" | "port" | "token";

const LINE2: Record<CellWord, Line2> = {
  "START?": "repo",
  QUESTION: "repo",
  "REVIEW?": "repo",
  PERMISSION: "repo",
  PLAN: "repo",
  REPORT: "repo",
  DESIGN: "repo",
  QA: "repo",
  "MERGE?": "repo",
  WORKING: "port",
  IDLE: "port",
  STARTING: "port",
  "MACHINE DOWN": "port",
  "PR · CI": "pr",
  "ON OTHERS": "pr",
  APPROVED: "pr",
  CONFLICT: "pr",
  "WAITING FOR": "pr",
  "CHANGES REQUESTED": "pr",
  "WAITS FOR MERGE": "pr",
  MERGED: "pr",
  TODO: "repo",
  HELD: "repo",
  BLOCKED: "repo",
  SKIPPED: "repo",
  CHAINED: "repo",
  UMBRELLA: "repo",
  RESUME: "repo",
  UNKNOWN: "token",
};

function line2For(item: HudItem, word: CellWord): string {
  switch (LINE2[word]) {
    case "token":
      return isKnownClass(item.class) ? (item.worker?.state ?? "") : item.class;
    case "port":
      return item.worker?.port === null || item.worker?.port === undefined
        ? String(item.n)
        : `${item.n} · :${item.worker.port}`;
    case "pr":
      return item.pr ? `#${item.pr.number}` : repoAndNumber(item);
    default:
      return repoAndNumber(item);
  }
}

/**
 * The tone of a cell's word outside the hive (the panel's state chip): each ask its own, the Worker's and the PR's
 * words the working one, the problems blocked, MERGED merged, and every other word idle (R9: CHAINED, UMBRELLA,
 * RESUME and UNKNOWN in the TODO look). The hive's cell takes its look from its state (`HexCell`).
 */
const CELL_TONES: Record<CellWord, Tone> = {
  "START?": "start",
  QUESTION: "question",
  "REVIEW?": "review",
  PERMISSION: "permission",
  PLAN: "plan",
  REPORT: "report",
  DESIGN: "design",
  QA: "qa",
  "MERGE?": "merge",
  WORKING: "working",
  STARTING: "working",
  "PR · CI": "working",
  "ON OTHERS": "working",
  CONFLICT: "working",
  "CHANGES REQUESTED": "working",
  "WAITING FOR": "working",
  APPROVED: "merge",
  IDLE: "idle",
  "WAITS FOR MERGE": "idle",
  TODO: "idle",
  HELD: "idle",
  CHAINED: "idle",
  UMBRELLA: "idle",
  RESUME: "idle",
  UNKNOWN: "idle",
  SKIPPED: "idle",
  BLOCKED: "blocked",
  "MACHINE DOWN": "blocked",
  MERGED: "merged",
};

/** The tone of a cell's word. */
export function cellTone(word: CellWord): Tone {
  return CELL_TONES[word];
}

/** The cell of one item. */
export type Hex = {
  id: ItemId;
  /** The cell's word (`state.word`). */
  label: CellWord;
  /** `label` on a phone (R15). */
  phoneLabel: string;
  state: CellState;
  line2: string;
  title: string;
  gates: GateWords;
  move: PrMove | null;
  next: string | undefined;
  n: ItemNumber;
  repo: string;
  itemClass: Class;
  workerState: WorkerState | null;
  review: string | null;
  prNumber: number | null;
  /** The batch chip the cell is under (`chipFor`, board 5.1). */
  chip: ChipValue;
  /** Its batch mark under the number (`batchMark`, D4: `E40`, `LOOSE`); null: no mark line. */
  mark: string | null;
  /**
   * The umbrellas whose territory it may sit on, the first first (`umbrellaPlaceFor`, issue #45): its epic batch's
   * epic, then its issue's parent. None: it sits on no territory.
   */
  umbrellas: readonly ItemId[];
  /** What a territory's counts line names it by, should it lead one (issue #45): its batch's mark when it is its batch's epic (`E40`), else `#<n>`. */
  epicName: string;
  /** Its agent runs a turn and the cell says so (issue #102): WORKING by its Worker or Agent, not by Jarvis's own work. */
  runsAgent: boolean;
};

/** Where a cell is in the workspace: its batch chip and its mark (`batches.ts`), and its umbrellas (`territory.ts`). */
export type CellPlace = Pick<Hex, "chip" | "mark"> & Partial<Pick<Hex, "umbrellas" | "epicName">>;

const NO_PLACE: CellPlace = { chip: LOOSE, mark: null };

const NO_FACTS: CellFacts = { asks: [], hostDown: false, held: null, paused: false, startInFlight: false, ratingInFlight: false, sessionIdle: false, relaying: false };

/**
 * The cell of one item: its state (`cellState`, from the Item and its `facts`), line 2, accessible title, the four
 * gate words and whose move, and its place (its batch chip and mark). An ask names the Item's short name on line 2.
 */
export function hexFor(item: HudItem, facts: CellFacts = NO_FACTS, place: CellPlace = NO_PLACE): Hex {
  const state = cellState(item, facts);
  return {
    id: itemId(item),
    label: state.word,
    phoneLabel: phoneWord(state.word),
    state,
    line2: line2For(item, state.word),
    title: item.title,
    gates: gateWordsOf(item.pr),
    move: item.pr ? prMoveOf(item) : null,
    next: item.next,
    n: item.n,
    repo: item.repo,
    itemClass: item.class,
    workerState: item.worker?.state ?? null,
    review: item.pr?.review ?? null,
    prNumber: item.pr?.number ?? null,
    umbrellas: [],
    epicName: `#${item.n}`,
    runsAgent: state.word === "WORKING" && jarvisActs(item) === null,
    ...place,
  };
}

/** Whether a cell is blocked: a blocked panel offers Retry and Skip. An ask takes the cell over, a host that is down too. */
export function isBlockedCell(hex: Pick<Hex, "label">): boolean {
  return hex.label === "BLOCKED";
}

/** The words of a PR's cell (R8, issue #128): its accessible name adds its gates and whose move it is. */
const PR_WORDS = ["PR · CI", "ON OTHERS", "APPROVED", "CONFLICT", "WAITING FOR", "CHANGES REQUESTED"] as const satisfies readonly CellWord[];

/** Whether a cell shows its PR's mini ring and whose move: a PR · CI cell (board 0.1). */
export function showsPrRing(hex: Pick<Hex, "label">): boolean {
  return hex.label === "PR · CI";
}

/** A cell's accessible name: its word and second word, its id and title; a PR's cell adds its gates and whose move it is. */
export function cellName(hex: Pick<Hex, "label" | "state" | "id" | "title" | "gates" | "move">): string {
  const sub = hex.state.sub === null || hex.state.sub === "?" ? "" : ` · ${hex.state.sub}`;
  const badge = hex.state.badge === "CP" ? ", cherry-pick" : "";
  const name = `${hex.label}${sub}${badge}, ${hex.id}, ${hex.title}`;
  const isPr = (PR_WORDS as readonly string[]).includes(hex.label);
  return isPr && hex.move ? `${name}, ${gateLabel(hex.gates)}, on ${hex.move.on}` : name;
}

const CLASS_RANKS: Partial<Record<string, number>> = {
  "in-review": 5,
  "cherry-pick": 5,
  todo: 6,
  chained: 6,
  resume: 6,
  umbrella: 6,
  blocked: 7,
  skipped: 8,
  done: 9,
};

const UNKNOWN_CLASS_RANK = 7;

/** What the rank of a cell depends on besides the cell. */
export type RankContext = {
  openQuestions: readonly Pick<StoredQuestion, "status" | "item" | "kind">[];
};

/**
 * The words whose cell waits on nobody, whatever its Worker's state: WORKING while Jarvis runs the checks, publishes or
 * answers (its Worker blocked, user-flow P1 Task 13, Ruling R47); HELD while the engine holds it (issue #30); MERGED and
 * SKIPPED, whose Worker the merge or the skip stopped (issue #114). Each ranks by its class (issue #133).
 */
const WAITS_ON_NOBODY: ReadonlySet<CellWord> = new Set<CellWord>(["WORKING", "HELD", "MERGED", "SKIPPED"]);

/** Whether a cell waits on the user beyond its asks: a blocked or failed Worker, or changes requested with no Worker. */
function waitsOnUser(hex: Hex): boolean {
  const hasChangesRequested = String(hex.review).toUpperCase() === "CHANGES_REQUESTED";
  if (WAITS_ON_NOBODY.has(hex.label)) {
    return false;
  }
  return (
    hex.workerState === "blocked" ||
    hex.workerState === "failed" ||
    (hasChangesRequested && hex.workerState === null)
  );
}

/**
 * How soon the user acts on a cell, 1 (an open question) to 9 (merged); the hive shows the lowest first. A cell
 * whose state asks the user (board 0.2's "needs you") ranks with the open questions, so a START? cell, whose gate
 * names no one Item, sorts with the other asks (Ruling 2-R23).
 */
export function actionabilityRank(hex: Hex, context: RankContext): number {
  const questions = context.openQuestions.filter((question) => awaitsAnswer(question) && question.item === hex.id);
  if (questions.length > 0) {
    return 1;
  }
  if (cellGroup(hex.label) === "needs-you") {
    return 1;
  }
  if (waitsOnUser(hex)) {
    return 3;
  }
  if (hex.workerState === "working" || hex.label === "WORKING") {
    return 4;
  }
  return CLASS_RANKS[hex.itemClass] ?? UNKNOWN_CLASS_RANK;
}

function compareIssueNumbers(left: ItemNumber, right: ItemNumber): number {
  if (typeof left === "number" && typeof right === "number") {
    return left - right;
  }
  if (typeof left !== typeof right) {
    return typeof left === "number" ? -1 : 1;
  }
  return String(left).localeCompare(String(right), "en", { numeric: true });
}

export function byActionability(context: RankContext) {
  return (left: Hex, right: Hex) =>
    actionabilityRank(left, context) - actionabilityRank(right, context) ||
    compareIssueNumbers(left.n, right.n) ||
    left.id.localeCompare(right.id);
}
