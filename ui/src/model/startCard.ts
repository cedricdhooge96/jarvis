/*
 * The start card (user-flow P3 Task 15; boards 4.4, 4.5 and P3-B; D5, D14; user-flow P4 lifted D11: each row's flow chip
 * offers the repository's flows): a batch's `start` Question
 * (`<batch id>-<k>`), or a loose Item's (`<item>-start-<k>`), one row per Item it would start; a batch's old gate (a
 * `confirm` `<batch id>-<k>` with `items`: the migrated `run-<k>`, and what a batch asks until the engine's Task 4) is
 * read as the same card; and the "Rate these N Items?" confirm (`<batch id>-rate-<k>`) that asks before any rating.
 * It replaced the gate's rows (`gate.ts`). Each card is dated by its own batch: an answered one shows until that
 * batch begins again, whatever other batch is newer. How many rows start now is the engine's `StartRow.startsNow`
 * (Ruling R22), and why a row waits its `StartRow.waits` (Ruling R34): the HUD forecasts nothing. A row marks a followed PR (`follows`) and an Item planned first.
 * The Reviews start card (the Review desk, board R.2) is a batch's card whose rows are review items (`StartRow.review`):
 * Start reads each PR and starts no Worker, so its rows have no flow, model or machine, and it counts reads.
 * Pure: no React, no transport.
 */
import type { Batch } from "../protocol/generated/Batch";
import type { BatchId } from "../protocol/generated/BatchId";
import type { ClassLabels } from "../protocol/generated/ClassLabels";
import type { CloneView } from "../protocol/generated/CloneView";
import type { FlowId } from "../protocol/generated/FlowId";
import type { HostName } from "../protocol/generated/HostName";
import type { HostView } from "../protocol/generated/HostView";
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Item } from "../protocol/generated/Item";
import type { ItemId } from "../protocol/generated/ItemId";
import type { RepoView } from "../protocol/generated/RepoView";
import type { Risk } from "../protocol/generated/Risk";
import type { RowChoice } from "../protocol/generated/RowChoice";
import type { Size } from "../protocol/generated/Size";
import type { StartAutomatic } from "../protocol/generated/StartAutomatic";
import type { StartRead } from "../protocol/generated/StartRead";
import type { StartRow } from "../protocol/generated/StartRow";
import type { StartWait } from "../protocol/generated/StartWait";
import type { Tier } from "../protocol/generated/Tier";
import { inboxAnswer } from "./inboxDocs";
import { flowPlanOf, planFirstOf, type Flows } from "./planFirst";
import { repoSettingsOf } from "./repoSettings";
import { sourceAssignees } from "./sources";
import { failedClonesOf } from "./ties";
import { clockTime } from "./time";
import { startTierWords, STEPS, tierWords } from "./tiers";
import type { StoredCommand, StoredItem, StoredQuestion } from "./types";

/** A batch's start card's id, `<batch id>-<k>`: the batch id `run` (the batch a store of schema 7 held) or `b<k>`. */
const BATCH_START_CARD = /^(run|b\d+)-\d+$/;

/** A batch's "Rate these N Items?" card's id, `<batch id>-rate-<k>` (spec §5.4: a source of more than ten Items). */
const RATE_CARD = /^(run|b\d+)-rate-\d+$/;

/** What the predicates read of a Question. */
type Asked = { id: string; kind: string; batch?: BatchId | null };

/**
 * Whether `question` is a start card: a `start` Question, or a batch's old gate (the engine's `gate::is_gate`: a
 * `confirm` whose id is `<batch id>-<k>`, not a request's "Which repository?" `run-<k>` `choice`). The one rule for it.
 */
export function isStartCard(question: Asked): boolean {
  return question.kind === "start" || (question.kind === "confirm" && BATCH_START_CARD.test(question.id));
}

/** Whether `question` is a batch's "Rate these N Items?" card: a `confirm` `<batch id>-rate-<k>`. */
export function isRateCard(question: Asked): boolean {
  return question.kind === "confirm" && RATE_CARD.test(question.id);
}

/**
 * The batch a start or rate card is of: a `start` Question's `batch` (none: a loose Item's), else its id's prefix. Any
 * other Question is of none.
 */
export function startCardBatch(question: Asked): BatchId | null {
  if (question.kind === "start") {
    return question.batch ?? null;
  }
  if (question.kind !== "confirm") {
    return null;
  }
  return (BATCH_START_CARD.exec(question.id) ?? RATE_CARD.exec(question.id))?.[1] ?? null;
}

/** Board 4.4's size words for a rating's size. */
export const SIZE_WORDS: Readonly<Record<Size, string>> = { one: "small", few: "medium", many: "large", repos: "many repos" };

/** Board 4.4's risk words for a rating's risk: no such risk is "low". */
export const RISK_WORDS: Readonly<Record<Risk, string>> = { none: "low", data: "data", guard: "guard" };

/** "small · low"; none while the Item is not rated. */
function sizeRiskOf(size: Size | null | undefined, risk: Risk | null | undefined): string | null {
  return size && risk ? `${SIZE_WORDS[size]} · ${RISK_WORDS[risk]}` : null;
}

/** What a row reads of its Item: its number and repository; an old gate's row also its Tier and rating. */
export type StartItem = Pick<Item, "repo" | "n" | "title"> & Partial<Pick<Item, "tier" | "rating" | "requestedReview">>;

/** What a start card reads beyond its Question. */
export type StartFacts = {
  /** The board's Items by id. */
  items: ReadonlyMap<ItemId, StartItem>;
  /** The workspace's batches: the card's name and repositories. */
  batches: Readonly<Partial<Record<BatchId, Batch>>>;
  /** The machines: which hold a repository's clone (the machine chip), and each one's agents at once (the footer). */
  hosts: readonly Pick<HostView, "name" | "clones" | "settings">[];
  /** The provider's words for a class (the model chip). */
  classes: ClassLabels | null;
  /** The inbox: each repository's newest `repoSettings` doc, its Workers' floor and ceiling (the model chip). */
  inbox: readonly InboxEntry[];
  /** The Items planned before their Worker ("Plan first" on, `plannedFirst`): a row's plan-first mark. */
  plansFirst: ReadonlySet<ItemId>;
  /** The connected repositories with their clones (`SnapshotFrame.repos`): a row whose clone failed offers Try again; none known by default. */
  repos?: readonly RepoView[];
};

/** One choice of a chip. */
export type ChipOption<V extends string> = { value: V; label: string };

/** One row of a start card, as the user reads it. */
export type StartRowView = {
  item: ItemId;
  /** "#102"; the id when the board does not hold the Item. */
  number: string;
  title: string;
  /** The flow's name ("Feature"), the chip's words where it cannot change. */
  flow: string;
  /** The flow it starts on: the engine's proposal, or the Item's pick. */
  flowId: FlowId;
  /** The flow chip's choices (board 4.4, P3's D11 lifted): the repository's flows; none on an old gate or a row in another batch. */
  flows: ChipOption<FlowId>[];
  /** The Tier it starts on; null while it is not rated. */
  tier: Tier | null;
  /** "sonnet, high"; null while it is not rated. */
  tierWords: string | null;
  /**
   * The model chip's choices (D14): the ladder's steps from the repository's floor to its ceiling, the row's own Tier
   * first when the engine put it outside them; none on an old gate or an Item not rated.
   */
  tiers: ChipOption<Tier>[];
  /** The machine it starts on; null when none holds its clone yet. */
  host: HostName | null;
  /** The machine chip's choices (D14): the machines that hold the repository's clone; none on an old gate. */
  hosts: HostName[];
  /** "small · low"; null while it is not rated. */
  sizeRisk: string | null;
  /** Its rating's risk: `data` and `guard` wear the board's risk tone; null while it is not rated. */
  risk: Risk | null;
  /** Its rating asks a Question first. */
  questionFirst: boolean;
  /** The other open batch it is in (§10 rule 8): listed, not counted, never started here. */
  inBatch: string | null;
  /** The PR the batch follows for the Item: Start lets the app act on it, and nothing starts; null for a start. */
  follows: number | null;
  /**
   * Start lets the Item go on and starts no Worker (Ruling R37): a `resume` Item (a hand-moved In Progress card), whose
   * Worker starts on the user's message to it; a `cherry-pick` Item with no PR, on its retry. Never `startsNow`.
   */
  resumes: boolean;
  /** The engine's answer: it starts at once on Start N (Ruling R22); false on an old gate, which says nothing. */
  startsNow: boolean;
  /** Why it waits when it does not start now, as the engine says it (Ruling R34); null when it says nothing. */
  waits: StartWait | null;
  /** Its repository's failed clones while it waits `cloneFailed` (P5-R39): Try again on each; none otherwise. */
  failedClones: CloneView[];
  /** For a `usage` wait, the engine's threshold of the rule that holds it (Task 7b M1); null while the probe reads the usage. */
  usageAbove: number | null;
  /**
   * Its Item is planned first ("Plan first" on): the planner runs before its Worker. Only on a row whose Start starts a
   * Worker: never on a followed PR, a row in another batch or a row that `resumes`.
   */
  plansFirst: boolean;
  /** Who has its issue when the user is not among them (issue #12): another person's issue; none otherwise. */
  assignedTo: string[];
  /** A review item's row (the Review desk): Start reads its PR, no Worker starts. */
  review: boolean;
  /** A review row's PR author, a bot's login without `[bot]` (board R.2); null on any other row. */
  author: string | null;
  /** How Start reads a review row's PR (the engine's `StartRow.read`); null on any other row. */
  read: StartRead | null;
  /** Board R.2's Read column: "new read", "by rule", "kept"; null on any other row. */
  readWords: string | null;
  /** A review row no answered card listed in its request round (the engine's `StartRow.newRow`): the head counts it. */
  newRow: boolean;
};

/** A start card, as the user reads it. */
export type StartCardView = {
  /** A batch's card (board 4.4), or a loose Item's one row (P3-B A). */
  shape: "batch" | "loose";
  /** A batch's old gate: its own options answer it, and its chips cannot change. */
  legacy: boolean;
  /** "START? · BATCH epic #40 · 9 ITEMS"; "START? · #24 · acme/demo". */
  head: string;
  /** A batch's repositories, at the head's end; null on a loose Item's card. */
  place: string | null;
  /** "Start these 9 Items?"; "Start #24 Date format in exports?". */
  title: string;
  rows: StartRowView[];
  /** The rows it counts: those in no other batch. */
  counted: number;
  /** The engine's line under the rows (how near a usage rule the week is); an old gate's evidence. */
  note: string | null;
  /** An old gate's plan (its `draft`), shown as written; null on a `start` Question. */
  plan: string | null;
  /**
   * Whose issues its batch takes and how many counted rows are other people's (issue #12): "Filter: all assignees · 2
   * of 9 assigned to other people", the count alone for a source with no board filter; null with neither.
   */
  assignees: string | null;
  /** How many counted rows are other people's issues. */
  others: number;
  /** The Reviews start card (board R.2): every row is a read of a PR, none a start. */
  reads: boolean;
  /** Board R.2's banner: what Start approves by itself where Send review is Automatic; null when no repository is. */
  automatic: string | null;
};

/** Board R.2's Read column. */
const READ_WORDS: Readonly<Record<StartRead, string>> = { new: "new read", byRule: "by rule", kept: "kept" };

/** "#102", or the id of an Item the board does not hold. */
function numberOf(id: ItemId, item: StartItem | undefined): string {
  return item ? `#${item.n}` : id;
}

/** Board R.2's "api #482": a review card lists PRs of many repositories, so each names its own. */
function prOf(id: ItemId, item: StartItem | undefined): string {
  return item ? `${item.repo.split("/").at(-1) ?? item.repo} #${item.n}` : id;
}

/** The model chip's choices for a row of `repo` on `tier`: its floor to its ceiling, `tier` first when outside them. */
function tierChoices(tier: Tier, repo: string | null, facts: StartFacts): ChipOption<Tier>[] {
  const { workerFloor, workerCeiling } = repoSettingsOf(repo ?? "", facts.inbox);
  const bounded: Tier[] = STEPS.slice(STEPS.indexOf(workerFloor), STEPS.indexOf(workerCeiling) + 1);
  const values = bounded.includes(tier) ? bounded : [tier, ...bounded];
  return values.map((value) => ({ value, label: tierWords(value, facts.classes) }));
}

/** The machine chip's choices for a row of `repo` on `host`: the machines that hold the clone, `host` first when none does. */
function hostChoices(host: HostName, repo: string | null, facts: StartFacts): HostName[] {
  const holding = facts.hosts.filter((each) => each.clones.some((clone) => clone.repo === repo)).map((each) => each.name);
  return holding.includes(host) ? holding : [host, ...holding];
}

/**
 * A wire row as the user reads it. A row in another batch has no chip to change. A followed PR's row keeps its chips:
 * nothing starts now, but the engine's later sessions of the Item (a fix round) take the machine and the Tier chosen
 * here (`startOn`); it has no plan-first mark, as no planner runs for a PR.
 */
function rowView(row: StartRow, facts: StartFacts): StartRowView {
  const item = facts.items.get(row.item);
  const repo = item?.repo ?? null;
  const counted = row.inBatch === null;
  const review = row.review === true;
  const starts = counted && row.follows === null && !row.resumes && !review;
  return {
    item: row.item,
    number: review ? prOf(row.item, item) : numberOf(row.item, item),
    title: row.title,
    flow: row.flows.find(([id]) => id === row.flow)?.[1] ?? row.flow,
    flowId: row.flow,
    flows: counted ? row.flows.map(([value, label]) => ({ value, label })) : [],
    tier: row.tier,
    tierWords: row.tier === null ? null : tierWords(row.tier, facts.classes),
    tiers: row.tier === null || !counted ? [] : tierChoices(row.tier, repo, facts),
    host: row.host,
    hosts: row.host === null || !counted ? [] : hostChoices(row.host, repo, facts),
    sizeRisk: sizeRiskOf(row.size, row.risk),
    risk: row.risk,
    questionFirst: row.questionFirst,
    inBatch: row.inBatch,
    follows: row.follows,
    resumes: row.resumes,
    startsNow: row.startsNow,
    waits: row.waits ?? null,
    failedClones: row.waits === "cloneFailed" && repo !== null ? failedClonesOf(facts.repos ?? [], repo) : [],
    usageAbove: row.usageAbove ?? null,
    plansFirst: starts && facts.plansFirst.has(row.item),
    assignedTo: row.assignedTo ?? [],
    review,
    author: review ? (item?.requestedReview?.author.replace(/\[bot\]$/, "") ?? null) : null,
    read: row.read ?? null,
    readWords: row.read === undefined ? null : READ_WORDS[row.read],
    newRow: row.newRow === true,
  };
}

/**
 * An old gate's row, read from the Item it lists: its Tier (and the rated one beside it when the engine clamped it, "sonnet,
 * high (rated opus, high)"), its rating's size and risk, a fixed Feature, no chip to change.
 */
function legacyRowView(id: ItemId, item: StartItem, facts: StartFacts): StartRowView {
  const tier = item.tier ?? null;
  return {
    item: id,
    number: numberOf(id, item),
    title: item.title,
    flow: "Feature",
    flowId: "feature",
    flows: [],
    tier,
    tierWords: startTierWords(item.tier, item.rating?.tier, facts.classes),
    tiers: [],
    host: null,
    hosts: [],
    sizeRisk: sizeRiskOf(item.rating?.signals?.size, item.rating?.signals?.risk),
    risk: item.rating?.signals?.risk ?? null,
    questionFirst: false,
    inBatch: null,
    follows: null,
    resumes: false,
    startsNow: false,
    waits: null,
    failedClones: [],
    usageAbove: null,
    plansFirst: false,
    assignedTo: [],
    review: false,
    author: null,
    read: null,
    readWords: null,
    newRow: false,
  };
}

/** "9 ITEMS", "1 ITEM". */
function itemCount(count: number): string {
  return `${count} ${count === 1 ? "ITEM" : "ITEMS"}`;
}

/** Repositories in the words the engine's own lines use for them, so the banner reads like the confirm card's line. */
function listed(words: readonly string[]): string {
  return words.length < 2 ? (words[0] ?? "") : `${words.slice(0, -1).join(", ")} and ${words.at(-1) ?? ""}`;
}

/** "web-app": board R.2's banner names a merge's repository by its short name. */
const shortName = (repo: string) => repo.split("/").at(-1) ?? repo;

/** Board R.2's banner for `automatic` over `reads` rows, in its words; null with none. */
function automaticLine(automatic: StartAutomatic | undefined, reads: number): string | null {
  if (automatic === undefined || (automatic.approvesIn.length === 0 && automatic.mergesIn.length === 0)) {
    return null;
  }
  const merges = automatic.mergesIn.length === 0 ? null : `bot PRs you approve in ${listed(automatic.mergesIn.map(shortName))} merge by their Merge step.`;
  if (automatic.approvesIn.length === 0) {
    return `The ${merges ?? ""}`;
  }
  const approves = listed(automatic.approvesIn);
  return `Send review is Automatic in ${approves}. Start reads ${reads} and approves the lane in ${approves}.${merges === null ? "" : ` Then the ${merges}`}`;
}

/** "Filter: all assignees": whose issues a batch's board source takes (issue #12); null for another source or no batch. */
function filterOf(batch: Batch | null): string | null {
  const words = batch === null ? null : sourceAssignees(batch.source);
  return words === null ? null : `Filter: ${words}`;
}

/** "Filter: all assignees · 2 of 9 assigned to other people" (issue #12); null with no filter words and no other people's row. */
function assigneesLine(batch: Batch | null, rows: readonly StartRowView[]): { assignees: string | null; others: number } {
  const counted = rows.filter((row) => row.inBatch === null);
  const others = counted.filter((row) => row.assignedTo.length > 0).length;
  const filter = filterOf(batch);
  const parts = [...(filter === null ? [] : [filter]), ...(others > 0 ? [`${others} of ${counted.length} assigned to other people`] : [])];
  return { assignees: parts.length > 0 ? parts.join(" · ") : null, others };
}

/** A batch's card over `rows`; `automatic`, a Reviews card's Send review Automatic fact. */
function batchCard(
  rows: StartRowView[],
  batchId: BatchId | null,
  legacy: boolean,
  { note, plan, automatic, since }: { note: string | null; plan: string | null; automatic?: StartAutomatic; since?: string },
  facts: StartFacts,
): StartCardView {
  const batch = batchId === null ? null : (facts.batches[batchId] ?? null);
  const counted = rows.filter((row) => row.inBatch === null).length;
  const repos = batch?.repos ?? [...new Set(rows.flatMap((row) => facts.items.get(row.item)?.repo ?? []))];
  const reads = rows.length > 0 && rows.every((row) => row.review);
  const name = batch?.name ?? batchId ?? "";
  const fresh = rows.filter((row) => row.newRow).length;
  // Board R.2: the head counts the new rows, and the time of the last Start stands in the place: a Reviews batch's
  // repositories grow with every PR, and the header's run line names them already.
  const what = reads
    ? {
        head: `START? · ${name}${fresh > 0 ? ` · ${fresh} NEW` : ""}`,
        place: since === undefined ? null : `since ${clockTime(since)}`,
        title: counted === 1 ? "Read this PR?" : `Read these ${counted} PRs?`,
      }
    : { head: `START? · BATCH ${name} · ${itemCount(counted)}`, place: repos.join(" · "), title: counted === 1 ? "Start this Item?" : `Start these ${counted} Items?` };
  return {
    shape: "batch",
    legacy,
    head: what.head,
    place: what.place,
    title: what.title,
    rows,
    counted,
    note,
    plan,
    ...assigneesLine(batch, rows),
    reads,
    automatic: reads ? automaticLine(automatic, counted) : null,
  };
}

/**
 * The start card of `question`: a `start` Question's rows (a loose Item's card has one), or an old gate's, one per
 * Item it lists that the state still holds, with its plan. Null for any other Question, and for an old gate that lists
 * no Item the state holds (an older engine's gate lists none, R21): that one stays a plain Yes and No.
 */
export function startCardOf(question: StoredQuestion, facts: StartFacts): StartCardView | null {
  if (question.kind === "start") {
    const rows = question.rows.map((row) => rowView(row, facts));
    if (question.batch !== null || question.item === null) {
      return batchCard(rows, question.batch, false, { note: question.note, plan: null, ...(question.automatic ? { automatic: question.automatic } : {}), ...(question.since ? { since: question.since } : {}) }, facts);
    }
    const item = facts.items.get(question.item);
    const [first] = question.rows;
    return {
      shape: "loose",
      legacy: false,
      head: `START? · ${numberOf(question.item, item)}${item ? ` · ${item.repo}` : ""}`,
      place: null,
      title: `Start ${numberOf(question.item, item)} ${first?.title ?? item?.title ?? ""}?`,
      rows,
      counted: rows.filter((row) => row.inBatch === null).length,
      note: question.note,
      plan: null,
      ...assigneesLine(null, rows),
      reads: false,
      automatic: null,
    };
  }
  if (question.kind !== "confirm" || !isStartCard(question)) {
    return null;
  }
  const rows = (question.items ?? []).flatMap((id) => {
    const item = facts.items.get(id);
    return item ? [legacyRowView(id, item, facts)] : [];
  });
  return rows.length === 0 ? null : batchCard(rows, startCardBatch(question), true, { note: question.evidence || null, plan: question.draft || null }, facts);
}

/** The flow, model and machine a user picked on a row, each only when picked. */
export type RowPick = { tier?: Tier; host?: HostName; flow?: FlowId };

/** The picks on a card's rows, by Item. */
export type RowPicks = ReadonlyMap<ItemId, RowPick>;

/** "2 start now", "1 starts now". */
const verb = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`;

/** The footer's parts for the rows of `waiting` held for their machine's free `room` (bounded resources), one per machine. */
function roomWaits(waiting: readonly Pick<StartRowView, "waits" | "host">[], room: "disk" | "memory"): string[] {
  const held = waiting.filter((row) => row.waits === room);
  return [...new Set(held.map((row) => row.host))].map((host) => {
    const words = `free ${room}${host === null ? "" : ` on ${host}`}`;
    return verb(held.filter((row) => row.host === host).length, `waits for ${words}`, `wait for ${words}`);
  });
}

/**
 * Board 4.4's footer for Start N (every counted row, on the chips the engine set), from the engine's `startsNow` and
 * `waits` per row (Rulings R22 and R34: the engine checks the machine's free places, the one limit since issue #35, whether the machine
 * is up, the pause and the usage rules, P3 Task 7): how many start now, how many ask the user first (a question
 * first), how many wait and for what ("wait for a free agent", "wait for free disk on <machine>", "wait: usage above
 * <t> %" with the engine's threshold (`usageAbove`, Task 7b M1; "wait: usage" while its probe reads it), "wait: paused", "wait: <machine> is down", "wait for the repository's setup", or plainly "wait" for a hold
 * the engine names no reason for), how many resume when the user messages them (Ruling R37: Start starts no Worker for
 * one), how many follow their PR (nothing starts for one), and the agents at once of the machines the starts and the
 * rows waiting for a free agent are on ("1 starts now · 1 waits for a free agent · agents at once: 2 on WSL Ubuntu").
 * It follows neither the switches nor the chips, as the button it describes does not: a second rule here would
 * disagree with the dispatch. The Reviews start card's counts its reads by the rows' `read` ("27 reads · 6 kept · 4 by
 * rule · 17 new", board R.2). Null on a loose Item's
 * card and on an old gate, whose rows name no machine.
 */
export function startFooter(view: StartCardView, facts: Pick<StartFacts, "hosts">): string | null {
  if (view.shape !== "batch" || view.legacy) {
    return null;
  }
  if (view.reads) {
    // Board R.2: a read takes no agent place and waits on no machine, so the starts' words would all be false.
    const kept = view.rows.filter((row) => row.inBatch === null);
    const count = (read: StartRead) => kept.filter((row) => row.read === read).length;
    const parts = [`${count("kept")} kept`, `${count("byRule")} by rule`, `${count("new")} new`].filter((part) => !part.startsWith("0 "));
    return [verb(view.counted, "read", "reads"), ...parts].join(" · ");
  }
  const counted = view.rows.filter((row) => row.inBatch === null);
  const starts = counted.filter((row) => row.follows === null && !row.resumes);
  const now = starts.filter((row) => row.startsNow).length;
  const asking = starts.filter((row) => !row.startsNow && row.waits === null && row.questionFirst).length;
  const waiting = starts.filter((row) => !row.startsNow && (row.waits !== null || !row.questionFirst));
  const count = (wait: StartWait | null) => waiting.filter((row) => row.waits === wait).length;
  const usage = waiting.filter((row) => row.waits === "usage");
  const thresholds = [...new Set(usage.map((row) => row.usageAbove))];
  const down = [...new Set(waiting.flatMap((row) => (row.waits === "machineDown" && row.host !== null ? [row.host] : [])))];
  const waits = [
    verb(count("agent"), "waits for a free agent", "wait for a free agent"),
    ...thresholds.map((above) => {
      const words = above === null ? "usage" : `usage above ${above} %`;
      return verb(usage.filter((row) => row.usageAbove === above).length, `waits: ${words}`, `wait: ${words}`);
    }),
    verb(count("paused"), "waits: paused", "wait: paused"),
    ...down.map((host) => {
      const on = waiting.filter((row) => row.waits === "machineDown" && row.host === host).length;
      return verb(on, `waits: ${host} is down`, `wait: ${host} is down`);
    }),
    verb(waiting.filter((row) => row.waits === "machineDown" && row.host === null).length, "waits: its machine is down", "wait: their machine is down"),
    verb(count("setup"), "waits for the repository's setup", "wait for the repository's setup"),
    verb(count("cloning"), "waits for its clone", "wait for their clones"),
    verb(count("cloneFailed"), "waits: its clone failed", "wait: their clones failed"),
    // Bounded resources: its machine's free disk or memory is under the floor, per machine.
    ...roomWaits(waiting, "disk"),
    ...roomWaits(waiting, "memory"),
    verb(count(null), "waits", "wait"),
  ].filter((part) => !part.startsWith("0 "));
  const resuming = counted.filter((row) => row.follows === null && row.resumes).length;
  const following = counted.filter((row) => row.follows !== null).length;
  // The machines whose agents at once the starts read: those the starts and the rows waiting for a free agent are on.
  const placed = starts.filter((row) => row.startsNow || row.waits === "agent");
  const machines = [...new Set(placed.flatMap((row) => (row.host === null ? [] : [row.host])))];
  const limits = machines.flatMap((name) => {
    const host = facts.hosts.find((each) => each.name === name);
    return host ? [`${host.settings.agentsAtOnce} on ${name}`] : [];
  });
  return [
    verb(now, "starts now", "start now"),
    ...(asking > 0 ? [verb(asking, "asks you first", "ask you first")] : []),
    ...waits,
    ...(resuming > 0 ? [verb(resuming, "resumes when you message it", "resume when you message them")] : []),
    ...(following > 0 ? [verb(following, "follows its PR", "follow their PRs")] : []),
    ...(limits.length > 0 ? [`agents at once: ${limits.join(", ")}`] : []),
  ].join(" · ");
}

/**
 * The Items on the open start cards' rows that are planned first: "Plan first" on (`planFirstOf`, the engine's
 * `planner::plan_first`), from the newest `plan` command and the Item's flow's Plan step and kind (`flowPlanOf`). The facts a
 * start card's plan-first mark reads.
 */
export function plannedFirst(
  questions: readonly StoredQuestion[],
  items: ReadonlyMap<ItemId, StoredItem>,
  commands: readonly StoredCommand[],
  flows: Flows,
): ReadonlySet<ItemId> {
  const listed = questions.flatMap((question) => (question.kind === "start" ? question.rows.map((row) => row.item) : []));
  return new Set(
    listed.filter((id) => {
      const item = items.get(id);
      return item !== undefined && planFirstOf(item, commands, flowPlanOf(flows, item))?.on === true;
    }),
  );
}

/** A press on a start card: Start every counted row, Start selected (the rows not left out), or Not now. */
export type StartPress = "start" | "start-selected" | "not-now";

type AnswerDoc = Extract<InboxDoc, { kind: "answer" }>;

/**
 * The answer doc of a press. A `start` Question's: `Start` or `Not now`; Start selected names the counted rows the user
 * left out (`leftOut`), and a Start carries the kept rows whose flow, model or machine chip changed (`rows`, D14; absent:
 * none; a row's `flow` only where its chip changed). An old gate's: its own options (Yes, No), its left-out rows on Start selected, never `rows`.
 */
export function startAnswer(
  question: StoredQuestion,
  view: StartCardView,
  press: StartPress,
  leftOut: ReadonlySet<ItemId>,
  picks: RowPicks,
  now: number,
): AnswerDoc {
  const options = question.kind === "confirm" ? question.options : [];
  const word = view.legacy ? (press === "not-now" ? (options[1] ?? "No") : (options[0] ?? "Yes")) : press === "not-now" ? "Not now" : "Start";
  const doc = inboxAnswer(question, word, [], now);
  if (press === "not-now") {
    return doc;
  }
  const counted = view.rows.filter((row) => row.inBatch === null);
  const out = press === "start-selected" ? counted.filter((row) => leftOut.has(row.item)).map((row) => row.item) : [];
  const rows: RowChoice[] = view.legacy
    ? []
    : counted.flatMap((row) => {
        const pick = out.includes(row.item) ? undefined : picks.get(row.item);
        const tier = pick?.tier !== undefined && pick.tier !== row.tier ? pick.tier : null;
        const host = pick?.host !== undefined && pick.host !== row.host ? pick.host : null;
        // The flow goes only where the user changed it (absent keeps the row's: the proposal and the label rules).
        const flow = pick?.flow !== undefined && pick.flow !== row.flowId ? pick.flow : null;
        return tier === null && host === null && flow === null ? [] : [{ item: row.item, tier, host, ...(flow === null ? {} : { flow }) }];
      });
  return { ...doc, ...(out.length > 0 ? { leftOut: out } : {}), ...(rows.length > 0 ? { rows } : {}) };
}

/** Whether an answer is an old gate's No: the option, or free text that reads no (the engine's `YesNo::read`, ASCII case-insensitive). */
function readsNo(answer: string): boolean {
  return /^no$/i.test(answer.trim());
}

/**
 * What an answered start card did: the rows it left out (an old gate's No: every row, the engine's
 * `gate::LEFT_OUT_ALL`, though its doc names none; else the answer's `leftOut`, which a migrated gate's answer may carry
 * with no `rows`) and the model and machine each changed row starts on.
 */
export function answeredStart(question: StoredQuestion, view: StartCardView): { leftOut: ReadonlySet<ItemId>; picks: RowPicks } {
  const leftOut = view.legacy && typeof question.answer === "string" && readsNo(question.answer) ? view.rows.map((row) => row.item) : (question.leftOut ?? []);
  const picks = new Map(
    (question.rowChoices ?? []).map((row): [ItemId, RowPick] => [
      row.item,
      { ...(row.tier === null ? {} : { tier: row.tier }), ...(row.host === null ? {} : { host: row.host }), ...(row.flow === undefined ? {} : { flow: row.flow }) },
    ]),
  );
  return { leftOut: new Set(leftOut), picks };
}

/** The "Rate these N Items?" card (board 4.5), as the user reads it. */
export type RateCardView = {
  /** "START? · BATCH label ui". */
  head: string;
  /** The batch's repositories. */
  place: string;
  /** "Rate these 24 Items?". */
  title: string;
  /** Why it asks: "A source with more than 10 Items asks first." */
  evidence: string | null;
  /** The engine's options, Rate first: the first is the card's gold button. */
  options: string[];
  /** Whose issues its batch takes (issue #12): "Filter: all assignees"; null for a source with no board filter. */
  assignees: string | null;
};

/** The rate card of `question` (`<batch id>-rate-<k>`); null for any other Question. */
export function rateCardOf(question: StoredQuestion, facts: Pick<StartFacts, "batches">): RateCardView | null {
  if (question.kind !== "confirm" || !isRateCard(question)) {
    return null;
  }
  const batchId = startCardBatch(question);
  const batch = batchId === null ? null : (facts.batches[batchId] ?? null);
  return {
    head: `START? · BATCH ${batch?.name ?? batchId ?? ""}`,
    place: (batch?.repos ?? []).join(" · "),
    title: question.question,
    evidence: question.evidence || null,
    options: question.options,
    assignees: filterOf(batch),
  };
}
