import { useSyncExternalStore } from "react";
import { WIDE_QUERY } from "../components/ui/shown";

function subscribe(onChange: () => void): () => void {
  const query = window.matchMedia(WIDE_QUERY);
  query.addEventListener("change", onChange);
  return () => query.removeEventListener("change", onChange);
}

function isWide(): boolean {
  return window.matchMedia(WIDE_QUERY).matches;
}

/**
 * Whether the window is at the wide breakpoint (`WIDE_QUERY`, 75rem: the three-column desktop), as
 * a script reads Tailwind's `wide:`; it follows the window as it is resized or turned.
 */
export function useWide(): boolean {
  return useSyncExternalStore(subscribe, isWide, () => false);
}
