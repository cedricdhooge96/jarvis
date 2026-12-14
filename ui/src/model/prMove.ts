/* A PR's gates and whose move it waits on, and what happens next to an Item. */
import linesJson from "../../../fixtures/hud-lines.json" with { type: "json" };
import type { GateWord } from "../protocol/generated/GateWord";
import type { Item } from "../protocol/generated/Item";
import type { PrWait } from "../protocol/generated/PrWait";
import type { WaitOwner } from "../protocol/generated/WaitOwner";
import type { ItemAskKind } from "./ask";
import { jarvisActText, jarvisActs } from "./step";
import type { GateWords, MoveTone } from "./types";

const GATE_WORDS: readonly (readonly GateWord[])[] = [
  ["ok", "conflict"],
  ["ok", "red", "run", "na"],
  ["ok", "wait", "stale", "changes"],
  ["ok", "differs", "run", "na"],
];

const FAILED_WORDS: readonly GateWord[] = ["conflict", "red", "wait", "differs"];

const GATE_LABELS: readonly Partial<Record<GateWord, string>>[] = [
  { ok: "no conflict", conflict: "merge conflict", na: "conflict not read yet" },
  { ok: "checks green", red: "checks red", run: "checks running", na: "no checks yet" },
  {
    ok: "review approved",
    wait: "review waiting",
    stale: "review needs a fresh approval",
    changes: "changes requested",
    na: "review not read yet",
  },
  { ok: "design pass", differs: "design differs", run: "design check running", na: "no design" },
];

const OWNERS: Record<WaitOwner, { chip: string; on: string }> = {
  jarvis: { chip: "JARVIS", on: "Jarvis" },
  reviewer: { chip: "REVIEWER", on: "review" },
  ci: { chip: "CI", on: "CI" },
  you: { chip: "YOU", on: "you" },
};

function gateWord(value: unknown, index: number): GateWord {
  if (value === true || value === "pass") {
    return "ok";
  }
  if (value === false) {
    return FAILED_WORDS[index] ?? "na";
  }
  return (GATE_WORDS[index] ?? []).includes(value as GateWord) ? (value as GateWord) : "na";
}

/**
 * The four gate words of a PR. An item written before the words carries booleans (and G4 as `pass` or null):
 * true is `ok`, false the gate's failing word, null `na`.
 */
export function gateWordsOf(pr: { gates?: unknown } | null | undefined): GateWords {
  const raw: unknown = pr?.gates;
  const gates: readonly unknown[] = Array.isArray(raw) ? raw : [];
  return [gateWord(gates[0], 0), gateWord(gates[1], 1), gateWord(gates[2], 2), gateWord(gates[3], 3)];
}

/**
 * Whether the Review gate does not apply while the gate beside it is read (issue #141): the Setup's Reviewers is
 * None, so Jarvis asks nobody. With the conflict gate unread too, the review gate is simply not read yet.
 */
export function reviewIsNotAsked(words: readonly string[]): boolean {
  return words[2] === "na" && words[0] !== "na";
}

/** The ring's accessible text: "no conflict, checks green, review waiting, design pass". */
export function gateLabel(words: readonly GateWord[]): string {
  if (words.every((word) => word === "na")) {
    return "gates not read yet";
  }
  return words
    .map((word, index) => (index === 2 && reviewIsNotAsked(words) ? "review not asked" : GATE_LABELS[index]?.[word]))
    .join(", ");
}

function derivedWait(words: readonly GateWord[]): PrWait {
  const [merge, checks, review, design] = words;
  const fixes = [
    merge === "conflict" && "the conflict",
    checks === "red" && "the failing checks",
    review === "changes" && "the requested changes",
    design === "differs" && "the design",
  ].filter((fix): fix is string => fix !== false);
  if (fixes.length > 0) {
    const text = fixes.length === 1 ? fixes[0] : `${fixes.slice(0, -1).join(", ")} and ${fixes.at(-1)}`;
    return { owner: "jarvis", who: null, text: `Jarvis fixes ${text}` };
  }
  if (review === "wait" || review === "stale") {
    return { owner: "reviewer", who: null, text: `A reviewer approves the ${review === "stale" ? "new " : ""}head` };
  }
  if (checks === "run" || checks === "na") {
    return { owner: "ci", who: null, text: checks === "run" ? "Checks are running" : "Checks have not started" };
  }
  if (design === "run") {
    return { owner: "jarvis", who: null, text: "Jarvis checks the design" };
  }
  // Every merge waits for the user's "Merge now" on the MERGE? card (Ruling 2-R27), as the engine's `pr_facts` says.
  return { owner: "you", who: null, text: "You decide the merge" };
}

function isWait(wait: PrWait | null | undefined): wait is PrWait {
  return Boolean(wait) && Object.hasOwn(OWNERS, wait?.owner ?? "") && typeof wait?.text === "string" && wait.text !== "";
}

/**
 * The tone of whose move it is, by board 0.1's rule (colour says who acts): the user's is gold; Jarvis's is cyan while
 * Jarvis acts, as its cell's WORKING or PR · CI, and red only when its Worker is stuck (blocked or failed, the cell's
 * BLOCKED; not while Jarvis runs the checks, publishes or answers: `jarvisActs`); a reviewer's or CI's is cyan. A
 * red gate is the ring's and its line's red, never the owner's.
 */
function ownerTone(owner: WaitOwner, item: Pick<Item, "worker" | "step" | "next" | "pr">): MoveTone {
  if (owner === "you") {
    return "attention";
  }
  const state = item.worker?.state;
  const isStuck = (state === "blocked" || state === "failed") && jarvisActs(item) === null;
  return owner === "jarvis" && isStuck ? "danger" : "progress";
}

const JARVIS_WORKS: PrWait = { owner: "jarvis", who: null, text: "Jarvis works on the PR" };


/**
 * The wait an Item's own state says, over its PR's gates: a blocked Item's reason (a PR closed without a merge, a
 * refused merge, …) is the user's move. On an in-review or cherry-pick Item, the engine's own `next` line says it
 * (a held fix, a row a gate holds or left out, …): the user's move, or Jarvis's while a Worker works; three lines,
 * shared through `fixtures/hud-lines.json`, read as their own sentences; while Jarvis runs the checks, pushes the fix
 * or answers (`jarvisActText`), Jarvis's. With no line, a Worker at work on the PR. Null when its state says nothing of the PR.
 */
function stateWait(item: Pick<Item, "class" | "worker" | "next" | "pr" | "step">): PrWait | null {
  if (item.class === "blocked") {
    return { owner: "you", who: null, text: nextText(item) };
  }
  if (item.class !== "in-review" && item.class !== "cherry-pick") {
    return null;
  }
  // While Jarvis runs the checks on a fix round's commit (user-flow P1 Task 13), pushes it or answers its threads
  // (Ruling R47), or writes the QA plan (issue #30): its move, though the Worker is blocked.
  const acting = jarvisActText(item);
  if (acting !== null) {
    return { owner: "jarvis", who: null, text: acting };
  }
  const isWorking = item.worker?.state === "working";
  // Step 12 switched off (Ruling R3 of P4): the engine's line names what fails, its stored move says the fix is the
  // user's ("You fix …: Follow CI and reviews is switched off"): the PR line is that move.
  if (item.next?.endsWith(`; ${linesJson.followIsOff}`) === true && isWait(item.pr?.wait)) {
    return item.pr.wait;
  }
  // Issue #128: a blocked or failed Worker is the cell's BLOCKED, whose line always says why, never another's wait.
  const state = item.worker?.state;
  const stuck = state === "blocked" || state === "failed" ? WORKER_NEXT[state] : undefined;
  switch (item.next) {
    case undefined:
    case "":
      return isWorking ? JARVIS_WORKS : stuck === undefined ? null : stuckWait(item, stuck);
    case linesJson.waitsForYourQa:
      return { owner: "you", who: null, text: "You test the fix: QA pending" };
    case linesJson.prIsADraft:
      return { owner: "you", who: null, text: "The PR is a draft" };
    default:
      return { owner: isWorking ? "jarvis" : "you", who: null, text: item.next };
  }
}

/**
 * The wait of a PR whose Worker is stuck (blocked or failed) with no line of the engine's (issue #128): the gates' own
 * wait when it is Jarvis's fix (its words say what the stuck Worker fixes), else `stuck`, the Worker's state in words:
 * Jarvis's move, red as the cell's BLOCKED, never a reviewer's or CI's wait under a BLOCKED cell.
 */
function stuckWait(item: Pick<Item, "pr">, stuck: string): PrWait {
  const gates = gatesWait(gateWordsOf(item.pr), item.pr?.wait);
  return gates?.owner === "jarvis" ? gates : { owner: "jarvis", who: null, text: stuck };
}

/**
 * The stored `pr.wait`, else one from the gate words; once G1 to G3 pass, the design check (G4) decides. Null while
 * no gate is read and nothing is stored.
 */
function gatesWait(words: GateWords, stored: PrWait | null | undefined): PrWait | null {
  if (words.every((word) => word === "na") && !isWait(stored)) {
    return null;
  }
  const isG1ToG3Clear = words.slice(0, 3).every((word) => word === "ok");
  if (isG1ToG3Clear && ["differs", "run"].includes(words[3])) {
    return derivedWait(words);
  }
  return isWait(stored) ? stored : derivedWait(words);
}

/** Whose move a PR waits on, with the texts the page shows for it. */
export type PrMove = {
  /** jarvis, reviewer, ci or you; null once merged or before the gates are read. */
  owner: WaitOwner | null;
  who: string | null;
  text: string;
  /** The leading words of `text` the page colours. */
  subject: string;
  chip: string;
  on: string;
  tone: MoveTone;
};

/**
 * Whose move a PR waits on: `owner` (jarvis, reviewer, ci, you; null once merged), `who`, the sentence `text` and
 * its `subject`, the chip and cell texts and its `tone`. Jarvis copies
 * `pr.wait` from the PR facts, which see G1 to G3; once those pass, the design check (G4) decides. An item without
 * `pr.wait` gets one from its gate words. The Item's own state comes first: a blocked Item's reason; on an in-review
 * or cherry-pick Item the engine's own `next` line, else a Worker at work on the PR.
 */
export function prMoveOf(item: Pick<Item, "pr" | "class" | "worker" | "next" | "step">): PrMove {
  const words = gateWordsOf(item.pr);
  if (item.class === "done") {
    return { owner: null, who: null, text: "Merged", subject: "", chip: "", on: "merged", tone: "merged" };
  }
  const wait = stateWait(item) ?? gatesWait(words, item.pr?.wait);
  if (!wait) {
    // A PR the board read found before the engine's first PR facts read: nothing to claim yet.
    return { owner: null, who: null, text: "Gates not read yet", subject: "", chip: "", on: "Jarvis", tone: "progress" };
  }
  const who = typeof wait.who === "string" && wait.who !== "" ? wait.who : null;
  const owner = OWNERS[wait.owner];
  const subjects = [who, owner.on, "Checks", "A reviewer", "A second reviewer", "You"].filter(Boolean);
  const subject = subjects.find((candidate) => wait.text.startsWith(`${candidate} `)) ?? "";
  return {
    owner: wait.owner,
    who,
    text: wait.text,
    subject,
    chip: owner.chip,
    on: who ?? owner.on,
    tone: ownerTone(wait.owner, item),
  };
}

/** A Worker whose start is in flight (the engine's `startInFlight`), in place of the working Worker's line. */
const STARTING_NEXT = "starting a worker";

const WORKER_NEXT: Partial<Record<string, string>> = {
  working: "a worker is on it",
  blocked: "the worker is blocked",
  failed: "the worker failed",
};

const CLASS_NEXT: Partial<Record<string, string>> = {
  done: "merged",
  skipped: "skipped",
  blocked: "blocked",
  chained: "waits for the item it is chained to",
  umbrella: "tracks its sub-issues",
  resume: "resumes its earlier work",
  todo: "waits for a free worker",
  "cherry-pick": "merged; its cherry-pick follows",
};

/**
 * The line of an Item with an open card that waits on the user, one per ask (the one place for these words): the
 * card's kind, so the line never says the Item waits for a worker or a review while the user holds the move
 * (board 0.1: the word says what). The merge and start asks have none: their lines come from the PR and the gate.
 */
const ASK_NEXT: Partial<Record<ItemAskKind, string>> = {
  plan: "waits for your answer on the plan",
  permission: "waits for your permission",
  question: "waits for your answer",
  review: "waits for your review",
  qa: "waits for your QA",
};

/**
 * What happens next to an item: its own `next`, else a line derived from its worker (a starting one's own), else the
 * line of the card that waits on the user (`ask`, its most urgent open ask; an Item with a live Worker has the engine's
 * own line), whose move its PR waits on (`pr.wait`), its review and class.
 */
export function nextText(item: Pick<Item, "next" | "worker" | "class" | "pr"> & { startInFlight?: boolean }, ask: ItemAskKind | null = null): string {
  if (item.next) {
    return item.next;
  }
  const workerNext = item.startInFlight === true ? STARTING_NEXT : item.worker ? WORKER_NEXT[item.worker.state] : undefined;
  if (workerNext) {
    return workerNext;
  }
  const askNext = ask ? ASK_NEXT[ask] : undefined;
  if (askNext) {
    return askNext;
  }
  const followsAPr = item.class === "in-review" || item.class === "cherry-pick";
  if (followsAPr && isWait(item.pr?.wait)) {
    return prMoveOf({ pr: item.pr, class: item.class, worker: item.worker, next: item.next }).text;
  }
  if (item.class === "in-review") {
    const review = String(item.pr?.review ?? "").toUpperCase();
    if (review === "CHANGES_REQUESTED") {
      return "changes requested";
    }
    return review === "APPROVED" ? "approved; waits for the merge gates" : "waits for a review";
  }
  return CLASS_NEXT[item.class] ?? "";
}
