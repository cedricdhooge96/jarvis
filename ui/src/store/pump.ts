import type { HudStore, StoreView } from "./store";
import type { TransitionEvent } from "./transitions";

/**
 * What takes a batch of transition events. `whileHidden` says whether it still wants them
 * while the page is hidden: the audio player does (a Question asked while the window sits in
 * the tray is still spoken), the motion slice does not (a flip nobody sees must not replay
 * when the window shows again).
 */
export type EventConsumer = {
  consume(events: TransitionEvent[], view: StoreView): void;
  whileHidden: boolean;
};

/** The page the pump runs in: whether anyone sees it. */
export type PageEnvironment = {
  isHidden(): boolean;
};

function browserPage(): PageEnvironment {
  return { isHidden: () => document.hidden };
}

/**
 * Drains the store's transition events outside React and hands each non-empty batch to every
 * consumer, once; a consumer that throws is logged and stops neither the next consumer nor the
 * next batch. Created once at startup, so StrictMode's double effects never see an event,
 * and a line is never said twice.
 *
 * The drain is a microtask of the publish that queued it, so the motion a snapshot calls for
 * renders in the same task as the view that shows it, before anything paints or any input
 * lands: a row that folds in mounts folding. (Drained a frame later, as it once was, the row
 * mounted at rest and collapsed to nothing under a press that had begun on its toggle, which
 * then released on the column below, so the row never opened: `e2e-app`'s gate's No.) Snapshots
 * that land in one task still make one batch. Two snapshots in separate tasks that each add a
 * Question each chime, and `play()` cancels the earlier spoken line (the per-frame drain spoke
 * "2 new questions" once); accepted as rare. A hidden page drains the same way, skipping the
 * consumers that do not want events while hidden.
 */
export function pumpEvents(
  store: HudStore,
  consumers: readonly EventConsumer[],
  page: PageEnvironment = browserPage(),
): () => void {
  let queued = false;
  let stopped = false;

  function drain(): void {
    queued = false;
    if (stopped) {
      return;
    }
    const events = store.drainEvents();
    if (events.length === 0) {
      return;
    }
    const hidden = page.isHidden();
    const view = store.getSnapshot();
    for (const consumer of consumers) {
      if (consumer.whileHidden || !hidden) {
        // Each consumer takes the batch apart: one that throws is logged, and the next still hears it.
        try {
          consumer.consume(events, view);
        } catch (error) {
          console.error("a transition consumer failed:", error);
        }
      }
    }
  }

  const unsubscribe = store.subscribe(() => {
    if (!queued) {
      queued = true;
      queueMicrotask(drain);
    }
  });
  return () => {
    stopped = true;
    unsubscribe();
  };
}
