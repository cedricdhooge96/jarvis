import { useCallback, useRef, useState } from "react";
import { sendCommand, type Send } from "../components/send";

/** The workspace's Pause and Resume: what the header's button and the paused banner's Resume share. */
export type PauseControl = {
  /** A `pause` or `resume` command is on its way: both buttons wait for it. */
  sending: boolean;
  /** Writes the command (`pause` or `resume`, no Item), unless one is on its way. */
  send(type: "pause" | "resume"): void;
};

/**
 * Pause ⇄ Resume (D6, board 6.6): one send lock for the header's button and the banner's Resume, so a double press
 * writes one command. A refused or failed write says why in the banner (`sendCommand`).
 */
export function usePause({ send, now, onNotice }: { send: Send; now: () => number; onNotice: (text: string | null) => void }): PauseControl {
  const [sending, setSending] = useState(false);
  const busy = useRef(false);
  const write = useCallback(
    (type: "pause" | "resume") => {
      if (busy.current) {
        return;
      }
      busy.current = true;
      setSending(true);
      void sendCommand(send, type, null, now(), onNotice).finally(() => {
        busy.current = false;
        setSending(false);
      });
    },
    [send, now, onNotice],
  );
  return { sending, send: write };
}
