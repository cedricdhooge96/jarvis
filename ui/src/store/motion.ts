import type { ItemId } from "../protocol/generated/ItemId";
import type { QuestionId } from "../protocol/generated/QuestionId";
import { arrivesWith } from "../model/cell";
import type { TransitionEvent } from "./transitions";

/**
 * The one-shot motion in play: the cells flipping, the cells arriving at BLOCKED or MERGED (board 0.1's flash and
 * sweep), the cards entering and the rows folding. Each id stays for its keyframe's length.
 */
export type Motion = {
  flipping: ReadonlySet<ItemId>;
  arriving: ReadonlySet<ItemId>;
  entering: ReadonlySet<QuestionId>;
  folding: ReadonlySet<QuestionId>;
};

export interface MotionStore {
  /** The same object until the motion changes (`useSyncExternalStore`). */
  getSnapshot(): Motion;
  subscribe(listener: () => void): () => void;
  /** Starts the motion a batch of transition events calls for. */
  note(events: readonly TransitionEvent[]): void;
}

/** How long a flipped cell holds its flip; the tests wait past it. */
export const FLIP_MS = 300;
/** How long a cell that arrived at BLOCKED or MERGED holds its arrival: the longer of the flash (600 ms) and the sweep (800 ms). */
export const ARRIVE_MS = 800;
/** How long a new card holds its enter; the tests wait past it. */
export const ENTER_MS = 250;
const FOLD_MS = 250;

type Part = keyof Motion;

export type Timer = (callback: () => void, ms: number) => void;

const defaultTimer: Timer = (callback, ms) => {
  setTimeout(callback, ms);
};

/** The HUD's motion slice, fed by `pumpEvents`; created once, outside React. */
export function createMotion(timer: Timer = defaultTimer): MotionStore {
  const listeners = new Set<() => void>();
  let motion: Motion = { flipping: new Set(), arriving: new Set(), entering: new Set(), folding: new Set() };

  function publish(next: Motion): void {
    motion = next;
    for (const listener of listeners) {
      listener();
    }
  }

  function change(part: Part, ids: readonly string[], add: boolean): Motion {
    const set = new Set<string>(motion[part]);
    for (const id of ids) {
      if (add) {
        set.add(id);
      } else {
        set.delete(id);
      }
    }
    return { ...motion, [part]: set };
  }

  function hold(part: Part, ids: readonly string[], ms: number): Motion {
    if (ids.length === 0) {
      return motion;
    }
    timer(() => publish(change(part, ids, false)), ms);
    return change(part, ids, true);
  }

  return {
    getSnapshot: () => motion,
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    note(events) {
      const before = motion;
      const ids = <K extends TransitionEvent["kind"]>(kind: K, pick: (event: Extract<TransitionEvent, { kind: K }>) => string) =>
        events.filter((event): event is Extract<TransitionEvent, { kind: K }> => event.kind === kind).map(pick);
      const flips = events.filter((event): event is Extract<TransitionEvent, { kind: "cell-flipped" }> => event.kind === "cell-flipped");
      motion = hold("flipping", flips.map((event) => event.itemId), FLIP_MS);
      motion = hold("arriving", flips.filter((event) => arrivesWith(event.word)).map((event) => event.itemId), ARRIVE_MS);
      motion = hold("entering", ids("card-entered", (event) => event.questionId), ENTER_MS);
      motion = hold("folding", ids("card-folded", (event) => event.questionId), FOLD_MS);
      if (motion !== before) {
        publish(motion);
      }
    },
  };
}
