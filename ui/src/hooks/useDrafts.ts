import { useCallback, useMemo, useState } from "react";

export type Drafts = {
  /** The draft typed for a Question; `undefined` when none was typed (a text Question then shows its prefill). */
  get(id: string): string | undefined;
  set(id: string, text: string): void;
  clear(id: string): void;
};

/**
 * The free answers typed so far, per Question id, held above the cards: a card that moves (a
 * newer Question stacks above it) or re-mounts keeps its text, and so does a card across an
 * engine restart, since the HUD keeps the last snapshot until the new engine's first.
 * A draft is cleared once its answer is sent.
 */
export function useDrafts(): Drafts {
  const [drafts, setDrafts] = useState<ReadonlyMap<string, string>>(() => new Map());
  const set = useCallback((id: string, text: string) => {
    setDrafts((current) => new Map(current).set(id, text));
  }, []);
  const clear = useCallback((id: string) => {
    setDrafts((current) => {
      if (!current.has(id)) {
        return current;
      }
      const next = new Map(current);
      next.delete(id);
      return next;
    });
  }, []);
  return useMemo(() => ({ get: (id: string) => drafts.get(id), set, clear }), [drafts, set, clear]);
}
