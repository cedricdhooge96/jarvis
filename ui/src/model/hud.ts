/**
 * The HUD's pure view model: what the page renders from the workspace, its Items, Questions and commands, and whether the
 * engine can be reached. Typed against the protocol (`../protocol/generated`). The rules live beside it, a file per
 * subject (`fromStore`, `hex`, `prMove`, `questionCard`, `questionColumn`, `items`, `request`, `messages`, `inboxDocs`,
 * `time`, `spoken`, `commands`, `types`, `cell`, `ask`, `held`, `question`, `mergeCard`, `cleanUpCard`, `disputeCard`, `splitCard`, `setupCard`, `planCard`, `reportCard`, `brainstorm`, `workspace`,
 * `historyWords`, `prLines`, `folder`, `step`, `batches`, `addWork`, `sources`, `batchMenu`, `batchReport`, `nextDay`, `ratingLine`, `flowLayers`, `fullPrompt`, `flowFile`,
 * `recommended`, `questionQueue`, `reviewCard`, `desk`, `territory`, `flower`, `workerChoice`, `agents`, `usageLimit`); this module
 * calls them and does not restate them.
 */
import type { EngineState } from "../protocol/generated/EngineState";
import type { EngineStatus } from "../protocol/generated/EngineStatus";
import type { HostView } from "../protocol/generated/HostView";
import type { ItemId } from "../protocol/generated/ItemId";
import type { ItemView } from "../protocol/generated/ItemView";
import type { SessionActivity } from "../protocol/generated/SessionActivity";
import type { BatchId } from "../protocol/generated/BatchId";
import type { BatchView } from "../protocol/generated/BatchView";
import type { Timestamp } from "../protocol/generated/Timestamp";
import type { Usage } from "../protocol/generated/Usage";
import type { UsageWindow } from "../protocol/generated/UsageWindow";
import type { Workspace } from "../protocol/generated/Workspace";
import { isObject } from "./json";
import { asksByItem } from "./ask";
import { relayingItems } from "./question";
import { ALL, batchChips, batchMark, chipFor, inHive, type BatchChip, type ChipValue } from "./batches";
import { cellFacts, cellState, type CellState } from "./cell";
import { clockTime } from "./time";
import { type GroupCounts, groupCounts, itemId } from "./items";
import { type Hex, hexFor, byActionability } from "./hex";
import { type QuestionCard, questionCard } from "./questionCard";
import { type StoredCommand, type HudItem, type StoredQuestion, awaitsAnswer } from "./types";
import { doneToday, isPaused, type AnyHistory } from "./workspace";
import { waitsOf } from "./held";
import { ratingInFlight, reviewOf, sessionOf, startInFlight } from "./starting";
import { agentsLine, lineCounts, type AgentsLine, type LineCounts } from "./agents";
import { usageLimitOf, type UsageLimitView } from "./usageLimit";
import { umbrellaPlaceFor } from "./territory";

/** The engine states in which the HUD cannot reach Jarvis: the app has no live engine to talk to. */
const OFFLINE_ENGINE_STATES: ReadonlySet<EngineState> = new Set(["stopped", "out-of-date"]);

/** Whether the HUD is offline: the shell's engine status says the engine is stopped or out of date. */
export function isOffline(engine: Pick<EngineStatus, "state">): boolean {
  return !isWritable(engine);
}

/** Whether the HUD can write to Jarvis: not while the engine is stopped or out of date, as no reply would come. */
export function isWritable(engine: Pick<EngineStatus, "state">): boolean {
  return !OFFLINE_ENGINE_STATES.has(engine.state);
}

const HOT_PERCENTAGE = 80;

const USAGE_WINDOWS: readonly (readonly ["5h" | "7d", "fiveHour" | "sevenDay", (iso: Timestamp) => string])[] = [
  ["5h", "fiveHour", (iso) => clockTime(iso)],
  ["7d", "sevenDay", (iso) => `${new Date(iso).toLocaleDateString("en-US", { weekday: "short" })} ${clockTime(iso)}`],
];

/** The account's usage as the page may meet it: any field may be missing. */
export type UsageSnapshot = { [K in keyof Usage]?: Usage[K] | null };

/** One usage window of the reactor's readout. */
export type UsageReadoutWindow = { key: "5h" | "7d"; used: number; resets: string; isHot: boolean };

/**
 * What the reactor shows of the account's usage (`workspace.usage`, D10): each window the last call reported. A
 * window whose reset has passed since then reads empty, as it is now. Null without a reading or with no window, so
 * the reactor keeps its tick ring and has no usage line.
 */
export function usageReadout(usage: UsageSnapshot | null | undefined, now: number): { windows: UsageReadoutWindow[] } | null {
  if (!isObject(usage)) {
    return null;
  }
  const windows = USAGE_WINDOWS.flatMap(([key, field, resetText]): UsageReadoutWindow[] => {
    const window: UsageWindow | null | undefined = usage[field];
    if (!isObject(window) || !Number.isFinite(window.usedPercentage)) {
      return [];
    }
    if (Date.parse(window.resetsAt) <= now) {
      return [{ key, used: 0, resets: "reset", isHot: false }];
    }
    const used = Math.min(Math.max(window.usedPercentage, 0), 100);
    return [{ key, used, resets: resetText(window.resetsAt), isHot: used >= HOT_PERCENTAGE }];
  });
  return windows.length > 0 ? { windows } : null;
}

/**
 * Where the workspace stands, as the state word and the reactor show it: `booting` before the first snapshot,
 * `offline` while the engine is down, `paused` while the user paused (D6), `working` while an agent works, else
 * `waiting`.
 */
export type ReactorState = "booting" | "offline" | "paused" | "working" | "waiting";

/** Everything the HUD renders. */
export type ViewModel = {
  reactorState: ReactorState;
  /** How many cells each group holds: the reactor's arcs (board 0.2 d). */
  groups: GroupCounts;
  /** The counts line's words (issue #102): "working" the agents that run, every other in-step cell waiting. */
  line: LineCounts;
  /** The agents that run now against the ticked machines' agents at once (issue #102), beside the usage line. */
  agents: AgentsLine;
  /** How many Items merged since local midnight, as of the snapshot (`doneToday`): the counts line's last word. */
  doneToday: number;
  hexes: Hex[];
  /** Each review item's cell state, which the hive leaves out and the desk draws on its row (boards R.0, R.3). */
  reviewCells: ReadonlyMap<ItemId, CellState>;
  /** The batch chips over the hive (board 5.1, D4); none while no batch has one. */
  chips: BatchChip[];
  questionCards: QuestionCard[];
  pendingCommands: StoredCommand[];
  offline: boolean;
  usage: ReturnType<typeof usageReadout>;
  /** While the usage limit holds work (a window at 100 %, not reset): when it goes on (issue #132). The header says PAUSED · USAGE LIMIT. Derived from the usage reading, never stored. */
  usageLimit: UsageLimitView | null;
};

/**
 * What `toViewModel` takes: the inputs `fromStore` gives (the workspace, null before the first snapshot, and the parked
 * Items), the snapshot's hosts, the shell's engine status and the current time in ms.
 */
export type ViewModelInput = {
  workspace: Pick<Workspace, "paused" | "usage" | "batches"> | null;
  items: readonly (HudItem & { history?: AnyHistory })[];
  questions: readonly StoredQuestion[];
  commands: readonly StoredCommand[];
  hosts: readonly Pick<HostView, "name" | "state" | "settings">[];
  parked: ReadonlySet<ItemId>;
  /** The snapshot's views of the Items (`itemViews`): each one's batch mark, whether its start is in flight and why it waits. None: no mark line, no start in flight, no hold. */
  itemViews?: Partial<Record<ItemId, ItemView>>;
  /** The snapshot's views of the batches (`batchViews`): each chip's ended count. None: 0. */
  batchViews?: Partial<Record<BatchId, BatchView>>;
  engine: EngineStatus;
  now: number;
};

/**
 * The state word of a workspace that holds a snapshot (`ReactorState`): `working` while a Worker is `working` and the
 * engine did not read its session idle (issue #102), also under an open card.
 */
function reactorStateOf(workspace: Pick<Workspace, "paused">, items: readonly (HudItem & { session?: SessionActivity })[], offline: boolean): ReactorState {
  if (offline) {
    return "offline";
  }
  if (isPaused(workspace)) {
    return "paused";
  }
  return items.some((item) => item.worker?.state === "working" && item.session !== "idle") ? "working" : "waiting";
}

/**
 * The reactor's counts under the shown chip (issue #13): the whole workspace's under All, else the cells the hive
 * shows under it (`cells`), so "39 need you" counts only the chip's Items.
 */
export function groupsUnderChip(groups: GroupCounts, cells: readonly Pick<Hex, "label">[], shown: ChipValue): GroupCounts {
  return shown === ALL ? groups : groupCounts(cells.map((cell) => cell.label));
}

/** The counts line under the shown chip, as `groupsUnderChip` (issue #102: "working" the agents that run). */
export function lineUnderChip(line: LineCounts, cells: readonly Pick<Hex, "label" | "runsAgent">[], shown: ChipValue): LineCounts {
  return shown === ALL ? line : lineCounts(cells);
}

export function toViewModel({ workspace, items, questions, commands, hosts, parked, itemViews, batchViews, engine, now }: ViewModelInput): ViewModel {
  const openQuestions = questions.filter(awaitsAnswer);
  const sources = { asks: asksByItem(openQuestions), hosts, parked, paused: isPaused(workspace), relaying: relayingItems(questions) };
  const chip = chipFor(workspace);
  const umbrellaPlace = umbrellaPlaceFor(workspace);
  const offline = workspace ? isOffline(engine) : false;
  const pendingCommands = commands.filter((command) => command.status === "pending");
  const factsOf = (item: ViewModelInput["items"][number]) => {
    const id = itemId(item);
    return cellFacts({ id, next: item.next ?? "", worker: item.worker, step: item.step, pr: item.pr, startInFlight: startInFlight(itemViews, id), ratingInFlight: ratingInFlight(itemViews, id), ...waitsOf(itemViews, id), ...sessionOf(itemViews, id), ...reviewOf(itemViews, id) }, sources);
  };
  const hexes = items
    .filter(inHive(workspace))
    .map((item) => hexFor(item, factsOf(item), { chip: chip(item), mark: batchMark(itemViews?.[itemId(item)]), ...umbrellaPlace(item) }))
    .toSorted(byActionability({ openQuestions }));
  // The hive leaves a review item out; its desk row draws the same cell words (boards R.0, R.3).
  const reviewCells = new Map(items.filter((item) => item.requestedReview !== undefined).map((item) => [itemId(item), cellState(item, factsOf(item))] as const));
  const agents = agentsLine(hexes, hosts);
  return {
    reactorState: workspace ? reactorStateOf(workspace, items.map((item) => ({ ...item, ...sessionOf(itemViews, itemId(item)) })), offline) : "booting",
    groups: groupCounts(workspace ? hexes.map((hex) => hex.label) : []),
    line: lineCounts(workspace ? hexes : []),
    agents,
    doneToday: workspace ? doneToday(items, now) : 0,
    hexes,
    reviewCells,
    chips: batchChips(workspace, items, batchViews),
    questionCards: openQuestions.map(questionCard),
    pendingCommands,
    offline,
    usage: usageReadout(workspace?.usage, now),
    usageLimit: usageLimitOf(workspace?.usage, now),
  };
}
