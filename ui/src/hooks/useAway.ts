import { useCallback, useEffect, useRef, useSyncExternalStore } from "react";
import { AWAY_SINCE_KEY, cameBack, SEEN_AT_KEY } from "../model/nextDay";
import type { Clock } from "../store/clock";
import type { ShellApi } from "../transport/shell";
import { readStored, writeStored } from "../store/stored";

/** How often a HUD in view writes when it was last seen: once a minute, not at each tick. */
const SEEN_EVERY_MS = 60 * 1000;

/** A time in ms the viewer's storage keeps under `key`; null when none is, or it does not read. */
function storedTime(key: string): number | null {
  const stored = readStored(key);
  const ms = stored === null || stored === "" ? Number.NaN : Number(stored);
  return Number.isFinite(ms) ? ms : null;
}

/** Whether the page says it is in view: a webview may still say so when its window is hidden. */
function pageInView(): boolean {
  return document.visibilityState !== "hidden";
}

/** Who reads the kept break: the HUD's strip. A write tells each. */
const listeners = new Set<() => void>();

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** The break the strip shows, as the viewer's storage keeps it. */
function keptBreak(): number | null {
  return storedTime(AWAY_SINCE_KEY);
}

/** Keeps the start of a break (`""`: none) and tells the strip. */
function keepBreak(value: string): void {
  writeStored(AWAY_SINCE_KEY, value);
  for (const listener of listeners) {
    listener();
  }
}

export type Away = {
  /** The start of the break the strip shows (ms); null: none. */
  since: number | null;
  /** Show or ✕: the strip goes, and the break is forgotten. */
  dismiss(): void;
};

/**
 * The HUD's away clock (D8 P3-E A, Ruling R26, board 7.1): the viewer's storage keeps when the HUD was last seen in view
 * (`SEEN_AT_KEY`), written at each snapshot and once a minute while in view, and when it leaves view. In view means the
 * page says so and, on the desktop, the shell's word on its window says so (`ShellApi.onWindowView`: hidden to the
 * tray or minimised is out of view, whatever the webview says). A break of an hour or more is found on the HUD's open
 * (the app was closed), when it comes back into view (the window was hidden or minimised), and at a tick or a snapshot
 * an hour or more after the last seen time (the machine slept). A screen lock while the machine stays awake and the
 * window stays shown has no portable signal: it counts only where the system hides or minimises the window, or the
 * machine sleeps. The break's start is kept (`AWAY_SINCE_KEY`) until Show or ✕, so a reload keeps the strip.
 */
export function useAway(clock: Clock, snapshotAt: number | null, shell: Pick<ShellApi, "onWindowView"> | null = null): Away {
  const since = useSyncExternalStore(subscribe, keptBreak);
  // The shell's last word on its window; shown until it says otherwise (a remote tab has no shell).
  const windowShown = useRef(true);

  /** The HUD is in view: a break before now is kept first (so a second run still finds it), then the HUD is seen now. */
  const seen = useCallback(
    (force: boolean) => {
      if (!pageInView() || !windowShown.current) {
        return;
      }
      const now = clock.now();
      const seenAt = storedTime(SEEN_AT_KEY);
      const latched = keptBreak();
      const start = cameBack({ seenAt, latched, now });
      if (start !== null && latched === null) {
        keepBreak(String(start));
      }
      if (force || seenAt === null || now - seenAt >= SEEN_EVERY_MS) {
        writeStored(SEEN_AT_KEY, String(now));
      }
    },
    [clock],
  );

  // On open: a break since the HUD was last seen (the app was closed).
  useEffect(() => {
    seen(true);
  }, [seen]);

  // Each snapshot while in view: the HUD is seen (after a sleep, the break first).
  useEffect(() => {
    if (snapshotAt !== null) {
      seen(false);
    }
  }, [seen, snapshotAt]);

  // The page or the window leaves view, or the page closes: it was last seen now. It comes back: a break since then.
  // Each tick: seen, or a break when the tick comes an hour after the last seen time (the machine slept).
  useEffect(() => {
    const leave = () => writeStored(SEEN_AT_KEY, String(clock.now()));
    const change = () => (pageInView() ? seen(true) : leave());
    const tick = () => seen(false);
    document.addEventListener("visibilitychange", change);
    window.addEventListener("pagehide", leave);
    const unsubscribe = clock.subscribe(tick);
    const unheard =
      shell?.onWindowView((shown) => {
        if (shown === windowShown.current) {
          return;
        }
        if (!shown && pageInView()) {
          leave();
        }
        windowShown.current = shown;
        if (shown) {
          seen(true);
        }
      }) ?? null;
    return () => {
      document.removeEventListener("visibilitychange", change);
      window.removeEventListener("pagehide", leave);
      unsubscribe();
      unheard?.();
    };
  }, [clock, seen, shell]);

  const dismiss = useCallback(() => keepBreak(""), []);

  return { since, dismiss };
}
