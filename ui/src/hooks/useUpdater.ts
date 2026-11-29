import { useCallback, useEffect, useRef, useState } from "react";
import type { UpdateRead } from "../model/settings/update";
import { refusalText, type ShellApi } from "../transport/shell";

export type Updater = {
  /** The check: running, answered, or refused by the shell. */
  read: UpdateRead;
  /** An Install is on its way: from the press until it fails (on success the app restarts). */
  installing: boolean;
  /** Why the last Install installed nothing; cleared by the next Install or Retry. */
  installRefusal: string | null;
  /** Checks again: the line reads "Checking…" until the answer. */
  retry(): void;
  /** Installs the release; a press while one is on its way sends nothing. */
  install(): void;
};

/**
 * About's updater (phase 4 plan, Task 5): it checks once when About opens, never on a timer nor on a
 * render, and again only on the user's Retry. Only the newest check's answer lands, and none once
 * About is gone. The release repository is public (D18): no token is asked, kept or sent.
 */
export function useUpdater(shell: ShellApi): Updater {
  const [read, setRead] = useState<UpdateRead>({ state: "checking" });
  const [installing, setInstalling] = useState(false);
  const [installRefusal, setInstallRefusal] = useState<string | null>(null);
  /** The newest check's number: an older check's answer lands nowhere. */
  const newest = useRef(0);
  /** Whether About still shows: once it is gone no answer lands and nothing checks again (no request for no one). */
  const alive = useRef(false);
  /** The lock, as a ref: a second press in the same tick is refused too. */
  const installLock = useRef(false);

  const ask = useCallback(() => {
    newest.current += 1;
    const mine = newest.current;
    shell.updateCheck().then(
      (status) => {
        if (alive.current && mine === newest.current) {
          setRead({ state: "read", status });
        }
      },
      (error: unknown) => {
        if (alive.current && mine === newest.current) {
          setRead({ state: "failed", reason: refusalText(error) });
        }
      },
    );
  }, [shell]);

  useEffect(() => {
    alive.current = true;
    ask();
    return () => {
      alive.current = false;
    };
  }, [shell, ask]);

  /** Checks again, unless About is gone. */
  const retry = useCallback(() => {
    if (!alive.current) {
      return;
    }
    setInstallRefusal(null);
    setRead({ state: "checking" });
    ask();
  }, [ask]);

  const install = useCallback(() => {
    if (installLock.current) {
      return;
    }
    installLock.current = true;
    setInstalling(true);
    setInstallRefusal(null);
    shell.updateInstall().catch((error: unknown) => {
      installLock.current = false;
      setInstalling(false);
      setInstallRefusal(refusalText(error));
    });
  }, [shell]);

  return { read, installing, installRefusal, retry, install };
}
