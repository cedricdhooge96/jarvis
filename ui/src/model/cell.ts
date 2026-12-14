/*
 * A hive cell's state (board 0.1): its word, its second word and its badge, by the first rule that holds, and the
 * facts the rules read beyond the Item. A cell flips when its word changes.
 */
import linesJson from "../../../fixtures/hud-lines.json" with { type: "json" };
import type { Class } from "../protocol/generated/Class";
import type { HostView } from "../protocol/generated/HostView";
import type { Item } from "../protocol/generated/Item";
import type { ReviewItemView } from "../protocol/generated/ReviewItemView";
import type { ItemId } from "../protocol/generated/ItemId";
import type { Worker } from "../protocol/generated/Worker";
import type { WorkerState } from "../protocol/generated/WorkerState";
import { ASK_WORDS, firstAsk, type ItemAskKind } from "./ask";
import { heldReason, isMachineHold, waitsForQaPort, type HeldReason } from "./held";
import { gateWordsOf, prMoveOf } from "./prMove";
import { isFixRound, jarvisActs, stepHold } from "./step";
import type { StoredItem } from "./types";

/** The state word a hive cell shows. */
export type CellWord =
  | "START?"
  | "QUESTION"
  | "REVIEW?"
  | "PERMISSION"
  | "PLAN"
  | "REPORT"
  | "DESIGN"
  | "QA"
  | "MERGE?"
  | "WORKING"
  | "IDLE"
  | "STARTING"
  | "PR · CI"
  | "ON OTHERS"
  | "APPROVED"
  | "CONFLICT"
  | "WAITING FOR"
  | "CHANGES REQUESTED"
  | "WAITS FOR MERGE"
  | "TODO"
  | "HELD"
  | "BLOCKED"
  | "MACHINE DOWN"
  | "MERGED"
  | "SKIPPED"
  | "CHAINED"
  | "UMBRELLA"
  | "RESUME"
  | "UNKNOWN";

/** A cell's second word: what a Worker does or Jarvis runs for it (R10; CHECKS, user-flow P1 Task 13; REVIEW, P2 Task 15; QA PLAN and RELAYING, issue #30), whose move a PR waits on (R8; the reviewer's login, `@<login>`, and READY TO MERGE, issue #128), why a start is held (R11; PAUSED, D6), a start in flight on a machine that is down (STARTING, D7), a waiting Item whose rating runs (RATING…) or came back (RATED, board 4.5, Ruling R48), or a `?` (no state gives it today: MERGE? is one word that already ends in `?`, Ruling 2-R31; the cell draws it for a later number-only state). */
export type CellSub = "READING" | "DEEP REVIEW" | "PLANNING" | "BUILDING" | "CHECKS" | "REVIEW" | "PUBLISH" | "FIXING" | "QA PLAN" | "RELAYING" | "REVIEWER" | `@${string}` | "READY TO MERGE" | "CI" | HeldReason | "PAUSED" | "STARTING" | "RATING…" | "RATED" | "?";

/** Who a cell's state asks to act (board 0.2): you, Jarvis, nobody yet, a problem, done; `none` counts nowhere. */
export type CellGroup = "needs-you" | "working" | "waits" | "problem" | "done" | "none";

/** A cell's state: its word, its second word, and the CP badge of a cherry-pick (R9). */
export type CellState = { word: CellWord; sub: CellSub | null; badge: "CP" | null };

/**
 * What the cell rules read beyond the Item: its asks (`ask.ts`), whether its Worker's host is down (R12), its hold
 * (R11), and whether the workspace is paused (D6).
 */
/**
 * `startInFlight`: the engine's fact that the Item's start is sent and its row has not shown (D7, Ruling R14).
 * `ratingInFlight`: the engine's fact that its rating is sent and not answered (board 4.5, Ruling R48).
 * `sessionIdle`: the engine read the Item's agent session and it runs no turn (issue #102, `itemViews[id].session`).
 * `relaying`: the user sent the Item's QA verdict (issue #30) or an answer to its Worker's question (issue #143) and the
 * engine has not relayed it to the Worker yet (`relayingItems`).
 * `review`: a review item's facts the engine derives (the Review desk, `itemViews[id].review`): its quick read runs, and
 * whose move it waits on after the user asked for changes; absent for an Item that is no review item.
 */
export type CellFacts = {
  asks: readonly ItemAskKind[];
  hostDown: boolean;
  held: HeldReason | null;
  paused: boolean;
  startInFlight: boolean;
  ratingInFlight: boolean;
  sessionIdle: boolean;
  relaying: boolean;
  review?: Pick<ReviewItemView, "reading" | "waitsFor">;
};

/** Every Class the protocol has: a Record, so a new one is a compile error here, not a silent UNKNOWN. */
const CLASSES: Record<Class, true> = {
  todo: true,
  "in-review": true,
  blocked: true,
  chained: true,
  umbrella: true,
  resume: true,
  done: true,
  skipped: true,
  "cherry-pick": true,
};

/** Every Worker state the protocol has, as `CLASSES`. */
const WORKER_STATES: Record<WorkerState, true> = { working: true, blocked: true, failed: true, done: true };

const KNOWN_CLASSES: ReadonlySet<string> = new Set(Object.keys(CLASSES));

const KNOWN_WORKER_STATES: ReadonlySet<string> = new Set(Object.keys(WORKER_STATES));

/** Whether an Item of `itemClass` ended (merged or skipped): a stopped Worker on it is no block (issue #114). */
const isEnded = (itemClass: Class): itemClass is "done" | "skipped" => itemClass === "done" || itemClass === "skipped";

/** Whether the HUD knows `itemClass`: an Item of a class it does not know shows UNKNOWN. */
export function isKnownClass(itemClass: string): boolean {
  return KNOWN_CLASSES.has(itemClass);
}

/** The class words of rule 6 that need no other fact; the PR's classes and `todo` read theirs (R8, R11). */
const CLASS_WORDS: Record<Exclude<Class, "in-review" | "cherry-pick" | "todo">, CellWord> = {
  done: "MERGED",
  skipped: "SKIPPED",
  blocked: "BLOCKED",
  chained: "CHAINED",
  umbrella: "UMBRELLA",
  resume: "RESUME",
};

/**
 * R10: what a working Worker does. A plan Agent plans; a cause (Research), design or brainstorm Agent has no second word; the Item's own
 * Worker fixes on a fix round (a failed check's before the PR too, user-flow P1 Task 13; a review's too) or on its PR,
 * else builds. The Review step's REVIEW is Jarvis's, not the Worker's (`jarvisActs`, Ruling R20).
 */
function workingSub(worker: Pick<Worker, "role">, item: Pick<Item, "pr" | "step">): CellSub | null {
  if (worker.role === "plan") {
    return "PLANNING";
  }
  if (worker.role !== undefined) {
    return null;
  }
  if (isFixRound(item)) {
    return "FIXING";
  }
  return item.pr ? "FIXING" : "BUILDING";
}

/**
 * R8: a PR's cell, from GitHub's state (issue #128), the first rule that holds: CONFLICT on a merge conflict (G1);
 * CHANGES REQUESTED when a review asks for changes (G3); APPROVED · READY TO MERGE when GitHub reads it approved, its
 * checks passed and the move is yours (the merge); PR · CI while its checks gate runs (its mini ring); WAITING FOR ·
 * @<reviewer> (or REVIEWER when no one is named) while the move is a reviewer's; else PR · CI while the move is
 * Jarvis's or yours, or with no move read, and ON OTHERS · CI while the move is CI's. Whose move is the HUD's one rule (`prMoveOf`), which the panel
 * and the accessible name read too: the Item's own `next` line first (a draft PR is yours), then `pr.wait`, then the
 * gates.
 */
function prState(item: Pick<Item, "class" | "worker" | "pr" | "next" | "step">): Pick<CellState, "word" | "sub"> {
  const [merge, checks, review] = gateWordsOf(item.pr);
  const move = prMoveOf(item);
  if (merge === "conflict") {
    return { word: "CONFLICT", sub: null };
  }
  if (review === "changes") {
    return { word: "CHANGES REQUESTED", sub: null };
  }
  if (item.pr?.review === "APPROVED" && checks === "ok" && move.owner === "you") {
    return { word: "APPROVED", sub: "READY TO MERGE" };
  }
  if (checks === "run") {
    return { word: "PR · CI", sub: null };
  }
  if (move.owner === "reviewer") {
    return { word: "WAITING FOR", sub: move.who === null ? "REVIEWER" : `@${move.who}` };
  }
  if (move.owner !== "ci") {
    return { word: "PR · CI", sub: null };
  }
  return { word: "ON OTHERS", sub: "CI" };
}

const plain = (word: CellWord, sub: CellSub | null = null): CellState => ({ word, sub, badge: null });

/**
 * A review item's state (board R.0), for one that is not taken over: a taken-over one runs a Worker on the bot's branch
 * and reads as any Item (WORKING · FIXING). Jarvis runs no fix on it, so after the user's approval its running checks
 * are CI's wait (WAITING FOR · CI, never PR · CI) and its red checks the author's move (WAITING FOR · @author); any
 * other move keeps the followed PR's word. Null for an Item that is no review item, or a taken-over one.
 */
function reviewState(item: Pick<Item, "class" | "worker" | "pr" | "next" | "step" | "requestedReview">, review: CellFacts["review"]): CellState | null {
  const requested = item.requestedReview;
  if (requested === undefined || requested.takenOver !== undefined) {
    return null;
  }
  if (requested.deep?.state === "running") {
    return plain("WORKING", "DEEP REVIEW");
  }
  if (isEnded(item.class)) {
    return plain(CLASS_WORDS[item.class]);
  }
  if (review?.reading === true) {
    return plain("TODO", "READING");
  }
  if (review?.waitsFor !== undefined) {
    return plain("WAITING FOR", `@${review.waitsFor}`);
  }
  if (requested.approvedHead === undefined || item.class !== "in-review") {
    return plain("TODO");
  }
  const followed = prState(item);
  const checks = gateWordsOf(item.pr)[1];
  if ((followed.word === "PR · CI" && checks === "run") || (followed.word === "ON OTHERS" && followed.sub === "CI")) {
    return plain("WAITING FOR", "CI");
  }
  if (followed.word === "PR · CI" && checks === "red") {
    return plain("WAITING FOR", `@${requested.author.replace(/\[bot\]$/, "")}`);
  }
  return plain(followed.word, followed.sub);
}

/**
 * The state of an Item's cell, the first rule that holds: (1) its most urgent ask (R7); (2) a class or a Worker
 * state the HUD does not know, UNKNOWN; (3) a Worker whose host is down, MACHINE DOWN (R12), also while Jarvis acts on
 * it (P2 Task 15: the checks and the publish run on that same host), with the sub-word STARTING while its start's row
 * has not shown (D7); (4) Jarvis acts, whatever the Worker's state
 * (its turn ended): WORKING · CHECKS while it runs the checks (user-flow P1 Task 13), WORKING · PUBLISH while it pushes
 * and opens the PR, WORKING · FIXING while it pushes a PR's fix round and answers its threads (Ruling R47; board 0.1
 * names no publish word, so PUBLISH is the HUD's), WORKING · QA PLAN while the QA author writes the tests before the QA
 * card (issue #30: never BLOCKED), all by `jarvisActs`, and WORKING · RELAYING while the user's sent QA verdict waits
 * for its relay to a Worker whose turn has ended (issue #30, the maintainer's decision of 2026-12-03: Jarvis's colour,
 * until the Worker's next turn starts; board 0.1 has no word for it, so RELAYING is the HUD's; an answer to the Worker's
 * own question waits the same way, issue #143, and at the review step only the engine's "runs the review" line is
 * WORKING · REVIEW: otherwise the cell follows the Worker, IDLE while its session runs no turn, BLOCKED once its turn
 * ended and nothing runs); then a done or skipped Item with no working
 * Worker reads its class, MERGED or SKIPPED (issue #114: its stopped Worker is no block); (5) a blocked or failed Worker, or a blocked
 * Item, that the engine holds, HELD with its reason (issue #30), else a blocked or failed Worker, BLOCKED; (6) a
 * working Worker, STARTING before its start lands, IDLE while the engine read its session and it runs no turn (issue
 * #102: its turn ended or was cut at the usage limit, the session alive), else WORKING with R10's word, but HELD ·
 * PAUSED while the pause holds its start or its next step (D6, its `next` the engine's `paused: ` lead); (7) by class, a PR's by R8 and a
 * todo's HELD by R11, or HELD · PAUSED while the workspace is paused (D6), else TODO, with RATING… while the engine's
 * rating runs for it (`ratingInFlight`) and RATED once it has a Tier (board 4.5, Ruling R48). A cherry-pick adds the CP
 * badge to rules 4, 6 and 7 (R9). A review item that is not taken over reads its own words after its asks (`reviewState`).
 */
export function cellState(item: Pick<Item, "class" | "worker" | "pr" | "next" | "step" | "tier" | "requestedReview">, facts: CellFacts): CellState {
  const ask = firstAsk(facts.asks);
  if (ask !== null) {
    return plain(ASK_WORDS[ask]);
  }
  const review = reviewState(item, facts.review);
  if (review !== null) {
    return review;
  }
  const worker = item.worker ?? null;
  if (!KNOWN_CLASSES.has(item.class) || (worker !== null && !KNOWN_WORKER_STATES.has(worker.state))) {
    return plain("UNKNOWN");
  }
  const badge = item.class === "cherry-pick" ? "CP" : null;
  // Issue #30: the sent QA verdict waits for its relay; once the Worker's next turn starts, its own word comes back.
  const acts = jarvisActs(item) ?? (facts.relaying && worker !== null && worker.state !== "working" ? "RELAYING" : null);
  if (facts.hostDown && (acts !== null || worker?.state === "working")) {
    return plain("MACHINE DOWN", acts === null && facts.startInFlight ? "STARTING" : null);
  }
  // Bounded resources: new work of the Item (a start or resume, its checks, an own command, an automated QA run, a dev
  // server, a model call) waits for its machine's free disk or memory, or for a build or model place. Nothing runs and
  // nobody acts: HELD with the reason, never WORKING.
  if (isMachineHold(facts.held)) {
    return plain("HELD", facts.held);
  }
  if (acts !== null) {
    return { word: "WORKING", sub: acts, badge };
  }
  // Issue #114: the merge or the skip stops a live Worker, which the engine then marks failed. The Item ended, so
  // nothing is blocked: its word is MERGED or SKIPPED, whether its worktree was kept or removed.
  if (isEnded(item.class) && worker?.state !== "working") {
    return plain(CLASS_WORDS[item.class]);
  }
  // Issue #102: a step the usage hold or the pause holds runs nothing and waits without the user: HELD with the hold's
  // reason, never WORKING nor BLOCKED. That is a Review whose Worker's turn ended (`blocked`), and a Worker that
  // reported the usage limit, `working` again with its resume held until the reset (issue #78).
  const hold = stepHold(item);
  if (hold === "USAGE" || (hold === "PAUSED" && facts.paused)) {
    return plain("HELD", hold);
  }
  // Issue #30: a blocked Item the engine holds (a free place, the usage window, a machine, another person's work) only
  // waits, and goes on without the user: HELD with the reason. BLOCKED is for what a person or an outside event ends.
  const blocked = worker?.state === "blocked" || worker?.state === "failed" || item.class === "blocked";
  if (blocked && worker?.state !== "working" && facts.held !== null) {
    return plain("HELD", facts.held);
  }
  // Issue #83: an Item at QA whose turn on the fixed QA port has not come; the engine hands the port on by itself.
  if (worker?.state === "blocked" && item.class !== "blocked" && waitsForQaPort(item.next)) {
    return plain("HELD", "QA PORT");
  }
  if (worker?.state === "blocked" || worker?.state === "failed") {
    return plain("BLOCKED");
  }
  // D6 (P3 Task 5): a start or a fix round the pause holds runs no agent (the engine's `paused: ` lead on `next`).
  if (facts.paused && item.next?.startsWith(linesJson.paused)) {
    return plain("HELD", "PAUSED");
  }
  if (worker?.state === "working") {
    if (facts.startInFlight) {
      return { word: "STARTING", sub: null, badge };
    }
    // Issue #102: WORKING only while an agent runs; a session that runs no turn holds a place in its step, no more.
    return facts.sessionIdle ? { word: "IDLE", sub: null, badge } : { word: "WORKING", sub: workingSub(worker, item), badge };
  }
  // Ruling R3 (user-flow P4): the flow's Merge is switched off, so the PR waits for the user's merge on GitHub, still.
  if (item.class === "in-review" && item.next === linesJson.mergeIsOff) {
    return { word: "WAITS FOR MERGE", sub: null, badge };
  }
  if (item.class === "in-review" || item.class === "cherry-pick") {
    return { ...prState(item), badge };
  }
  if (item.class === "todo") {
    if (facts.paused) {
      return plain("HELD", "PAUSED");
    }
    // Board 4.5 (Ruling R48): RATING… while the engine's rating runs, RATED once it came back (the engine rates a `todo`
    // with no Tier).
    return facts.held === null ? plain("TODO", facts.ratingInFlight ? "RATING…" : item.tier === undefined ? null : "RATED") : plain("HELD", facts.held);
  }
  return plain(CLASS_WORDS[item.class]);
}

const GROUPS: Record<CellWord, CellGroup> = {
  "START?": "needs-you",
  QUESTION: "needs-you",
  "REVIEW?": "needs-you",
  PERMISSION: "needs-you",
  PLAN: "needs-you",
  REPORT: "needs-you",
  DESIGN: "needs-you",
  QA: "needs-you",
  "MERGE?": "needs-you",
  WORKING: "working",
  STARTING: "working",
  "PR · CI": "working",
  "ON OTHERS": "working",
  // Issue #128: Jarvis fixes a conflict and requested changes; a reviewer acts; the approved PR's merge is yours.
  CONFLICT: "working",
  "CHANGES REQUESTED": "working",
  "WAITING FOR": "working",
  APPROVED: "needs-you",
  IDLE: "waits",
  "WAITS FOR MERGE": "waits",
  TODO: "waits",
  HELD: "waits",
  CHAINED: "waits",
  UMBRELLA: "waits",
  RESUME: "waits",
  BLOCKED: "problem",
  "MACHINE DOWN": "problem",
  MERGED: "done",
  SKIPPED: "none",
  UNKNOWN: "none",
};

/** Who a cell's word asks to act (board 0.2): a skipped or unknown cell is in no group. */
export function cellGroup(word: CellWord): CellGroup {
  return GROUPS[word];
}

/** R15: the short words a phone cell shows. */
const PHONE_WORDS: Partial<Record<CellWord, string>> = {
  QUESTION: "ASK",
  PERMISSION: "ALLOW?",
  "MACHINE DOWN": "DOWN",
  "ON OTHERS": "OTHERS",
  "WAITING FOR": "WAITS",
  "CHANGES REQUESTED": "CHANGES",
  "WAITS FOR MERGE": "MERGE OFF",
  STARTING: "STARTS",
};

/** A cell's word on a phone (R15), where the long words take a short one. */
export function phoneWord(word: CellWord): string {
  return PHONE_WORDS[word] ?? word;
}

/** R21: the short forms of the long sub-words on a phone, so the three lines fit the cell and the word still says why. */
const PHONE_SUBS: Partial<Record<CellSub, string>> = {
  "NO FREE MACHINE": "NO MACHINE",
  "TWO ACCOUNTS": "2 ACCOUNTS",
  "CLONE FAILED": "NO CLONE",
  "OTHER PERSON": "PERSON",
  "READY TO MERGE": "READY",
};

/** `PHONE_SUBS` read by any word: a JSX text child is a plain string. */
const PHONE_SUB_OF: Partial<Record<string, string>> = PHONE_SUBS;

/**
 * A cell's second word on a phone (D3, page "P2 look decisions" L3 B; R21): the same word one size smaller, and a long
 * one its short form (`PHONE_SUBS`).
 */
export function phoneSub(sub: string): string {
  return PHONE_SUB_OF[sub] ?? sub;
}

/**
 * R12: whether `worker` is working on a host the snapshot says is `unreachable`. An out-of-date host is not down,
 * and a Worker whose start has not landed names no host, so it is never on a host that is down. While Jarvis acts on
 * the Item (`jarvisActs`: the checks, the publish) its Worker's turn has ended and the engine keeps it `blocked`, but
 * the work still runs on its host: `jarvisActs` says so, and a blocked Worker counts (P2 Task 15).
 */
export function isHostDown(
  worker: Pick<Worker, "state" | "host"> | null | undefined,
  hosts: readonly Pick<HostView, "name" | "state">[],
  { jarvisActs: acts = false }: { jarvisActs?: boolean } = {},
): boolean {
  if (!worker?.host || !(worker.state === "working" || (acts && worker.state === "blocked"))) {
    return false;
  }
  return hosts.find((host) => host.name === worker.host)?.state.type === "unreachable";
}

/** What an Item's cell facts are built from: each Item's asks (`asksByItem`), the snapshot's hosts, the parked Items, the pause and the Items whose QA verdict waits for its relay (`relayingItems`). */
export type FactSources = {
  asks: ReadonlyMap<ItemId, readonly ItemAskKind[]>;
  hosts: readonly Pick<HostView, "name" | "state">[];
  parked: ReadonlySet<ItemId>;
  /** Whether the workspace is paused (`isPaused`, D6). */
  paused: boolean;
  /** The Items whose sent QA verdict the engine has not relayed yet (`relayingItems`, issue #30). */
  relaying: ReadonlySet<ItemId>;
};

/** The facts of one Item's cell: its asks, whether its Worker's host is down (R12), its hold (R11), the pause (D6), the engine's start and rating in flight, its session's turn (issue #102) and its QA verdict's relay (issue #30). */
export function cellFacts(
  item: Pick<StoredItem, "id" | "next" | "worker" | "step" | "pr" | "startInFlight" | "ratingInFlight" | "waits" | "session" | "review">,
  sources: FactSources,
): CellFacts {
  const relaying = sources.relaying.has(item.id);
  const review = item.review === undefined ? {} : { review: { reading: item.review.reading, ...(item.review.waitsFor === undefined ? {} : { waitsFor: item.review.waitsFor }) } };
  return {
    ...review,
    asks: sources.asks.get(item.id) ?? [],
    // The relay runs on the Worker's machine, as the checks and the publish do.
    hostDown: isHostDown(item.worker, sources.hosts, { jarvisActs: relaying || jarvisActs(item) !== null }),
    held: heldReason(item, sources.parked),
    // A parked Item waits for nothing the pause holds: the engine neither starts nor holds it (as `heldReason`).
    paused: sources.paused && !sources.parked.has(item.id),
    startInFlight: item.startInFlight === true,
    ratingInFlight: item.ratingInFlight === true,
    sessionIdle: item.session === "idle",
    relaying,
  };
}

/** The words whose arrival plays once (board 0.1): BLOCKED flashes, MERGED sweeps its check. */
const ARRIVALS: ReadonlySet<CellWord> = new Set<CellWord>(["BLOCKED", "MERGED"]);

/** Whether a cell that flips to `word` plays its arrival. */
export function arrivesWith(word: CellWord): boolean {
  return ARRIVALS.has(word);
}

/** The lines a cell's word takes on a desktop: MACHINE DOWN (board 0.1), WAITS FOR MERGE and CHANGES REQUESTED on two, every other word on one. */
export function wordLines(word: CellWord): readonly string[] {
  return word === "MACHINE DOWN" ? ["MACHINE", "DOWN"] : word === "WAITS FOR MERGE" ? ["WAITS", "FOR MERGE"] : word === "CHANGES REQUESTED" ? ["CHANGES", "REQUESTED"] : [word];
}

/**
 * The Items whose cell shows another word in `after` than in `before`: a cell flips when it is in both and its
 * word changed, so a new cell does not flip. Each names the word it flipped to.
 */
export function flippedCells(before: ReadonlyMap<ItemId, CellWord>, after: ReadonlyMap<ItemId, CellWord>): { id: ItemId; word: CellWord }[] {
  return [...after].filter(([id, word]) => before.has(id) && before.get(id) !== word).map(([id, word]) => ({ id, word }));
}
