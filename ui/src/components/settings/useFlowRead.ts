import { useEffect, useEffectEvent, useState } from "react";
import type { Read } from "./flowReads";

/** Where a read stands: on its way, answered, or why it could not be. */
export type ReadState<T> = { state: "reading" } | { state: "read"; result: T } | { state: "failed"; why: string };

/**
 * One read a tool page makes when it opens (`flows.compare`, `flows.history`, `flows.export`): reading, then its answer
 * or why not. A page that closes first takes no answer. `again`: a key of what the answer depends on (the Save page's:
 * the repository's flows and whether changes are staged); when it changes the page reads again, and is reading until
 * the new answer comes, an older answer never shown over it.
 */
export function useFlowRead<T>(load: () => Promise<Read<T>>, again = ""): ReadState<T> {
  const [read, setRead] = useState<{ key: string; state: ReadState<T> }>({ key: again, state: { state: "reading" } });
  const start = useEffectEvent(load);
  useEffect(() => {
    let open = true;
    void start().then((answer) => {
      if (open) {
        setRead({ key: again, state: answer.ok ? { state: "read", result: answer.result } : { state: "failed", why: answer.why } });
      }
    });
    return () => {
      open = false;
    };
  }, [again]);
  // Derived, not set in the effect: an answer for another key reads as on its way.
  return read.key === again ? read.state : { state: "reading" };
}
