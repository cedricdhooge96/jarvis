/** The part of `Storage` the HUD uses: a viewer's choices kept across reloads. */
export type KeyValueStorage = Pick<Storage, "getItem" | "setItem">;

/**
 * The page's `localStorage`, or null where reading it throws (a blocked-storage getter, which a
 * private window or a locked-down browser has; the webview never blocks it).
 */
export function safeStorage(): KeyValueStorage | null {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

/** The value stored under `key`; null when none is, or the storage refuses the read. */
export function readStored(key: string, storage: KeyValueStorage | null = safeStorage()): string | null {
  try {
    return storage?.getItem(key) ?? null;
  } catch {
    return null;
  }
}

/** Stores `value` under `key`; blocked storage keeps the choice for this session only. */
export function writeStored(key: string, value: string, storage: KeyValueStorage | null = safeStorage()): void {
  try {
    storage?.setItem(key, value);
  } catch {
    // Blocked storage: the choice lasts this session only.
  }
}
