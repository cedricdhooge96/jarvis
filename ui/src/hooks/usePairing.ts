import { useCallback, useId, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { errorText, replyError, type Send } from "../components/send";
import { pairingEnd, pairResultOf, type IssuedCode } from "../model/gateway";
import type { GatewayPairResult } from "../protocol/generated/GatewayPairResult";
import type { GatewayView } from "../protocol/generated/GatewayView";
import type { Clock } from "../store/clock";

/** A code the engine gave, the name it is for, and the devices paired before it. */
export type Pairing = GatewayPairResult & IssuedCode;

export type PairingState = {
  /** The Remote HUD section shows its second step, Pair a device. */
  open: boolean;
  /** The live code and what it is for; null before the first, and once it expired, paired or the gateway went off. */
  pairing: Pairing | null;
  /** The name of the device that paired with the last code: the step closed by itself. Null once the step opens again. */
  paired: string | null;
  /** The name the last code was for once it expired: the step says why its name field is back. Null at the next Pair or once the step is left. */
  expired: string | null;
  /** A `gateway.pair` is on its way: a second press sends nothing, and a code held is about to be replaced. */
  sending: boolean;
  /** Why the last Pair gave no code, one line each; empty when it gave one. */
  reasons: string[];
  /** Opens the step: the code it holds, else its name field. */
  show(): void;
  /** Back on the phone, or Escape: the step shuts and keeps its code for the next open. */
  hide(): void;
  /**
   * Cancel, and Settings' close (`dismiss`): the step shuts and its code goes, here only: the engine
   * keeps it until it expires or a new Pair replaces it, and a reply still on its way counts for nothing.
   */
  cancel(): void;
  dismiss(): void;
  /** Asks the engine for a code for `name`; New code asks again with the same name, replacing it. */
  pair(name: string): Promise<void>;
};

type PairingOptions = {
  send: Send;
  onNotice(text: string | null): void;
  /** The snapshot's gateway: a code goes once it is off or a device paired with it (`pairingEnd`). */
  gateway: GatewayView | null;
  /** The HUD's clock: a code goes at its expiry. */
  clock: Clock;
  /** The store's engine generation now: a code goes once the engine that issued it restarted (it kept the code in memory only). */
  readGeneration(): number;
};

const NO_SUBSCRIPTION = () => () => {};

/**
 * Settings' Pair a device (Remote Part B, spec §5.3; Settings spec §6): the step's open, the request
 * in flight, the code the engine gave and its reasons when it gave none. Page-level state, held by
 * the HUD beside the drafts, so a code issued while another section of Settings shows is
 * still there when the Remote HUD section shows again. It is dropped, not only hidden, as soon as
 * `pairingEnd` gives a reason: the gateway went off (on again brings no old code back), the engine
 * restarted, it expired (then the step says so), or a device paired with it (then the step closes
 * by itself and names the device); and when Settings closes (`dismiss`). A refusal also goes to the HUD's notice, as every write's does, a malformed
 * reply too; a code clears it.
 */
export function usePairing({ send, onNotice, gateway, clock, readGeneration }: PairingOptions): PairingState {
  const reqPrefix = useId();
  // Never reset: a Cancel or close moves it on, so a reply sent before it matches no later run.
  const runs = useRef(0);
  const inFlight = useRef<number | null>(null);
  const [open, setOpen] = useState(false);
  const [sending, setSending] = useState(false);
  const [pairing, setPairing] = useState<Pairing | null>(null);
  const [paired, setPaired] = useState<string | null>(null);
  const [expired, setExpired] = useState<string | null>(null);
  const [reasons, setReasons] = useState<string[]>([]);

  // The clock is read only while a code is held, and only as the model's word on it (`pairingEnd`):
  // the HUD re-renders once, when the code ends, never at each tick.
  const end = useSyncExternalStore(pairing === null ? NO_SUBSCRIPTION : clock.subscribe, () =>
    pairing === null ? null : pairingEnd(pairing, gateway, clock.now(), readGeneration()),
  );
  // A code no longer live is dropped at once (state adjusted while rendering, so no frame shows it).
  if (pairing !== null && end !== null) {
    setPairing(null);
    if (end === "paired") {
      setPaired(pairing.name);
      setOpen(false);
    } else if (end === "expired") {
      setExpired(pairing.name);
    }
  }
  // Off: there is nothing to pair with, so the step shuts too, and what it said goes with it.
  if (open && gateway !== null && !gateway.enabled) {
    setOpen(false);
    setExpired(null);
  }

  const drop = useCallback(() => {
    runs.current += 1;
    inFlight.current = null;
    setSending(false);
    setOpen(false);
    setPairing(null);
    setPaired(null);
    setExpired(null);
    setReasons([]);
  }, []);

  const show = useCallback(() => {
    setPaired(null);
    setOpen(true);
  }, []);
  // Leaving the step keeps its code, not the note of an expired one.
  const hide = useCallback(() => {
    setOpen(false);
    setExpired(null);
  }, []);

  const devices = gateway?.devices;
  const pair = useCallback(
    async (name: string): Promise<void> => {
      if (inFlight.current !== null) {
        return;
      }
      runs.current += 1;
      const run = runs.current;
      inFlight.current = run;
      setSending(true);
      setExpired(null);
      const before = new Set((devices ?? []).map(({ id }) => id));
      let refused: string[];
      // The engine replaces its code only when it answers ok: a refusal leaves the shown one live.
      let replaced = false;
      let code: Pairing | null = null;
      try {
        const reply = await send({ type: "gateway.pair", req: `${reqPrefix}-pair-${run}`, name });
        refused = reply.ok ? [] : replyError(reply).split("\n");
        replaced = reply.ok;
        if (reply.ok) {
          try {
            // The generation the reply came from: the store settles it in the view before it resolves.
            code = { ...pairResultOf(reply.result), name, before, generation: readGeneration() };
          } catch (error) {
            refused = [errorText(error)];
          }
        }
      } catch (error) {
        refused = [errorText(error)];
      }
      if (runs.current !== run) {
        // Cancelled, or Settings closed, while it was on its way: its code is not shown.
        return;
      }
      inFlight.current = null;
      setSending(false);
      setReasons(refused);
      if (replaced) {
        // A malformed answer still replaced the engine's code: the one shown no longer pairs.
        setPairing(code);
      }
      onNotice(refused.length === 0 ? null : `Pair not sent: ${refused.join("; ")}`);
    },
    [send, onNotice, reqPrefix, devices, readGeneration],
  );

  return useMemo(
    () => ({ open, pairing, paired, expired, sending, reasons, show, hide, cancel: drop, dismiss: drop, pair }),
    [open, pairing, paired, expired, sending, reasons, show, hide, drop, pair],
  );
}
