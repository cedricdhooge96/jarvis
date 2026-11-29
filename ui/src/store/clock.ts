/**
 * The HUD's time slice, apart from the snapshot store: it ticks at 1 Hz, so a tick
 * re-renders only what reads the clock (the countdowns). `now()` holds its value between
 * ticks, so it is a valid `useSyncExternalStore` snapshot.
 */
export interface Clock {
  now(): number;
  subscribe(listener: () => void): () => void;
}

const TICK_MS = 1_000;

/** A clock pinned to one instant, for fixtures and tests: it never ticks. */
export function fixedClock(iso: string): Clock {
  const pinned = Date.parse(iso);
  if (Number.isNaN(pinned)) {
    throw new RangeError(`not an instant: ${iso}`);
  }
  return { now: () => pinned, subscribe: () => () => {} };
}

/**
 * The wall clock. Its interval runs only while someone listens. `now()` always returns the
 * value read at the last tick or subscribe, never `Date.now()` itself: React reads a snapshot
 * twice per render and logs "The result of getSnapshot should be cached" when the reads differ.
 */
export function systemClock(): Clock {
  const listeners = new Set<() => void>();
  let timer: ReturnType<typeof setInterval> | null = null;
  let current = Date.now();

  function tick(): void {
    current = Date.now();
    for (const listener of listeners) {
      listener();
    }
  }

  return {
    now: () => current,
    subscribe(listener) {
      listeners.add(listener);
      if (timer === null) {
        current = Date.now();
        timer = setInterval(tick, TICK_MS);
      }
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0 && timer !== null) {
          clearInterval(timer);
          timer = null;
        }
      };
    },
  };
}
