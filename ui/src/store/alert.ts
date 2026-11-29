import type { TransitionEvent } from "./transitions";

/**
 * The in-page alert of a remote tab (spec §5.4, Ruling RB-11): a phone refuses a plain
 * `Notification` and gets no `notify` frame, so the Questions the store announces
 * (`questions-announced`) are counted here, a consumer of the store's transitions as the voice
 * is, and the HUD's banner slot shows the count until the viewer dismisses it or the Questions
 * are answered.
 */
export interface QuestionAlert {
  /** How many Questions came since the last dismiss; 0 shows nothing (`useSyncExternalStore`). */
  getSnapshot(): number;
  subscribe(listener: () => void): () => void;
  /**
   * Counts the Questions a batch of transition events announced, never more than `open`, the
   * Questions still open in the snapshot the batch came from: answered ones drop out, and none
   * left hides the alert.
   */
  note(events: readonly TransitionEvent[], open: number): void;
  dismiss(): void;
}

export function createQuestionAlert(): QuestionAlert {
  const listeners = new Set<() => void>();
  let count = 0;

  function set(next: number): void {
    if (next === count) {
      return;
    }
    count = next;
    for (const listener of listeners) {
      listener();
    }
  }

  return {
    getSnapshot: () => count,
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    note(events, open) {
      let announced = 0;
      for (const event of events) {
        if (event.kind === "questions-announced") {
          announced += event.count;
        }
      }
      set(Math.min(count + announced, open));
    },
    dismiss: () => set(0),
  };
}
