import { useEffect, useEffectEvent, useRef, useState } from "react";
import { notificationTarget, type NotificationTarget } from "../model/notificationClick";
import { refusalText, type ShellApi } from "../transport/shell";

/** The notifications toggle: the shell's choice once read, and its press. */
export type NotificationsChoice = { on: boolean; toggle(): void };

/**
 * The shell's notifications choice (spec item 10, Ruling I-2): null in a remote tab (no shell) and
 * until the first read lands, so the bell never shows a state it does not know. A press asks the
 * shell for the other choice and shows it once the shell kept it; a refusal (`io`) leaves the
 * choice as it was and says why through `onNotice`, as other shell failures do. A press while one
 * is on its way does nothing.
 */
export function useNotificationsChoice(shell: ShellApi | null, onNotice: (text: string | null) => void): NotificationsChoice | null {
  const [on, setOn] = useState<boolean | null>(null);
  const busy = useRef(false);
  // Whether the banner shows this toggle's last failure.
  const failed = useRef(false);
  useEffect(() => {
    if (!shell) {
      return;
    }
    let live = true;
    shell.notifications().then(
      (read) => live && setOn(read),
      (error: unknown) => live && onNotice(`Notifications not read: ${refusalText(error)}`),
    );
    return () => {
      live = false;
    };
  }, [shell, onNotice]);
  if (!shell || on === null) {
    return null;
  }
  return {
    on,
    toggle() {
      if (busy.current) {
        return;
      }
      busy.current = true;
      const next = !on;
      shell.setNotifications(next).then(
        () => {
          setOn(next);
          // A press the shell kept takes this toggle's own failure off the banner.
          if (failed.current) {
            failed.current = false;
            onNotice(null);
          }
        },
        (error: unknown) => {
          failed.current = true;
          onNotice(`Notifications not changed: ${refusalText(error)}`);
        },
      ).finally(() => {
        busy.current = false;
      });
    },
  };
}

/**
 * Clicks on the shell's notifications (spec item 4): each one's target (`notificationTarget`)
 * handed to `open`. A click that comes before the first snapshot (the click that launched the app)
 * waits for it, and is dropped then if its Question is gone; a gone Question opens nothing. `read`
 * is the HUD's read of the newest snapshot, null before the first. A remote tab has no shell, so no click.
 */
export function useNotificationClicks(
  shell: ShellApi | null,
  read: Parameters<typeof notificationTarget>[1],
  open: (target: Extract<NotificationTarget, { kind: "open" }>) => void,
): void {
  // The click that waits for the first snapshot; a ref, so StrictMode's second subscribe keeps it.
  const waiting = useRef<string | null>(null);
  const settle = useEffectEvent(() => {
    const question = waiting.current;
    if (question === null) {
      return;
    }
    const target = notificationTarget(question, read);
    if (target.kind === "wait") {
      return;
    }
    waiting.current = null;
    if (target.kind === "open") {
      open(target);
    }
  });
  useEffect(() => {
    if (!shell) {
      return;
    }
    return shell.onNotificationClick((question) => {
      waiting.current = question;
      settle();
    });
  }, [shell]);
  // A snapshot came: a click that waited for one is read now.
  useEffect(() => {
    if (read !== null) {
      settle();
    }
  }, [read]);
}
