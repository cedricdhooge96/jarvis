/**
 * The tests' seed of one batch (user-flow P3 Task 1, renamed from `run.ts` in Task 11): `workspaceOfBatch` writes a
 * workspace of batch `run` from the old Run's shape (`LiveBatch`, the sample `liveBatch.sample.json`). No HUD reader is
 * left: the main screen reads the workspace itself (`workspace.ts`), a start card its own batch (`startCard.ts`) and
 * Settings each open batch's repositories (`settings/view.ts`, P3 Task 17).
 * Pure: no DOM, no I/O.
 *
 * The wakes (`lastWake`, `nextWake`) are gone from the wire; the tests' sample keeps `lastWake` as a fixed time.
 */
import type { Batch } from "../protocol/generated/Batch";
import type { HudState } from "../protocol/generated/HudState";
import type { Iteration } from "../protocol/generated/Iteration";
import type { Source } from "../protocol/generated/Source";
import type { Timestamp } from "../protocol/generated/Timestamp";
import type { Usage } from "../protocol/generated/Usage";

/** Where the batch is: `working` while one of its Workers lives, else `waiting`; `stopped` once done or closed. */
export type LiveBatchState = "booting" | "working" | "waiting" | "stopped";

/** The account's usage as the last call showed it (`workspace.usage`). */
export type LiveBatchUsage = Usage;

/** The newest batch, in the shape the older readers take. */
export type LiveBatch = {
  state: LiveBatchState;
  iteration: Iteration | null;
  source: Source;
  repos: Array<string>;
  /** Never set since protocol 9 (the stored wakes are gone). */
  lastWake?: Timestamp | null;
  /** Never set since protocol 9 (the stored wakes are gone). */
  nextWake?: Timestamp | null;
  /** The workspace's usage, which a test seed writes with its batch. */
  agent?: LiveBatchUsage;
  beganAt?: number;
  boardError?: string;
};

/** A `LiveBatch`'s state as the batch's: booting, open while it works or waits, closed once stopped. */
function batchStateOf(state: LiveBatchState): Batch["state"] {
  return state === "booting" ? "booting" : state === "stopped" ? "closed" : "open";
}

/**
 * The workspace of one batch `run` (the id a store of schema 7's batch keeps) holding `batch` (the inverse of
 * `liveBatchOf`): the tests' seeds.
 */
export function workspaceOfBatch(live: LiveBatch | null): HudState["workspace"] {
  const empty: HudState["workspace"] = { batches: {}, looseBeganAt: null, paused: null };
  if (live === null) {
    return empty;
  }
  const batch: Batch = {
    id: "run",
    name: "My iteration",
    // A seed's mark under each of its cells (D4): the engine's for an iteration source whose number it has not read.
    mark: "IT",
    source: live.source,
    iteration: live.iteration,
    state: batchStateOf(live.state),
    agentsAtOnce: 2,
    newItems: "ask",
    repos: live.repos,
    beganAt: live.beganAt ?? 0,
    ...(live.boardError === undefined ? {} : { boardError: live.boardError }),
  };
  return { ...empty, batches: { run: batch }, ...(live.agent === undefined ? {} : { usage: live.agent }) };
}
