import { useCallback, useMemo, useRef, useState } from "react";

export type SendLock = {
  /** Whether a send for `id` is on its way: its controls are locked. */
  has(id: string): boolean;
  /** Takes the lock for `id`; false when a send already holds it (one press, one doc). */
  start(id: string): boolean;
  finish(id: string): void;
};

/**
 * The ids whose send is on its way, held above the component that
 * sends: a composer that leaves the panel (another Item selected, or the HUD unable to write for
 * an engine restart) and comes back while its message is still on its way stays locked, so it
 * cannot write the message twice. The lock is a ref as well as state, so a second press in the
 * same tick (before the locked render) is refused too.
 */
export function useSendLock(): SendLock {
  const held = useRef<Set<string>>(new Set());
  const [shown, setShown] = useState<ReadonlySet<string>>(() => new Set());
  const start = useCallback((id: string) => {
    if (held.current.has(id)) {
      return false;
    }
    held.current.add(id);
    setShown(new Set(held.current));
    return true;
  }, []);
  const finish = useCallback((id: string) => {
    held.current.delete(id);
    setShown(new Set(held.current));
  }, []);
  return useMemo(() => ({ has: (id: string) => shown.has(id), start, finish }), [shown, start, finish]);
}
