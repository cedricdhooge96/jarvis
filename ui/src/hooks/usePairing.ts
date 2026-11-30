import { useCallback, useId, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { errorText, replyError, type Send } from "../components/send";
import { pairingEnd, pairResultOf, remoteStage, type IssuedCode } from "../model/gateway";
import type { GatewayPairResult } from "../protocol/generated/GatewayPairResult";
import type { GatewayView } from "../protocol/generated/GatewayView";
import type { Clock } from "../store/clock";

/** A code the engine gave, its pair address (the QR code's, D5), and the devices paired before it. */
export type Pairing = GatewayPairResult & IssuedCode;

export type PairingState = {
  /** The live code; null before the first, and once it expired, was spent, or the Remote HUD is served no more. */
  pairing: Pairing | null;
  /** The last code expired: the section offers a new one, and asks for none by itself (D5). Null at the next ask. */
  expired: boolean;
  /**
   * A code was asked since the Remote HUD came on (or since Settings opened): the section asks for one by itself only
   * while this is false, so a refusal or an expiry never loops. It is false again once the Remote HUD is served no
   * more, and when Settings closes.
   */
  asked: boolean;
  /** A `gateway.pair` is on its way: a second press sends nothing, and a code held is about to be replaced. */
  sending: boolean;
  /** Why the last ask gave no code, one line each; empty when it gave one. */
  reasons: string[];
  /** Asks the engine for a code (`gateway.pair {}`, D5): a new one replaces the one held. */
  pair(): Promise<void>;
  /**
   * Settings' close: the code goes, here only (the engine keeps it until it expires or a new ask replaces it), and a
   * reply still on its way counts for nothing.
   */
  dismiss(): void;
};

type PairingOptions = {
  send: Send;
  onNotice(text: string | null): void;
  /** The snapshot's gateway: a code goes once the Remote HUD is served no more, or a device paired with a code (`pairingEnd`). */
  gateway: GatewayView | null;
  /** The HUD's clock: a code goes at its expiry. */
  clock: Clock;
  /** The store's engine generation now: a code goes once the engine that issued it restarted (it kept the code in memory only). */
  readGeneration(): number;
};

const NO_SUBSCRIPTION = () => () => {};

/**
 * Settings' Remote HUD QR code (user-flow P6, D5, board 7.4): the ask in flight, the code the engine gave with its pair
 * address, and its reasons when it gave none. Page-level state, held by the HUD beside the drafts, so a code asked
 * while another section of Settings shows is still there when the Remote HUD section shows again. It is dropped, not
 * only hidden, as soon as `pairingEnd` gives a reason: the Remote HUD is served no more (on again brings no old code
 * back), the engine restarted, it expired (then the section offers a new one), or a device paired with a code; and
 * when Settings closes (`dismiss`). A refusal also goes to the HUD's notice, as every write's does, a malformed reply
 * too; a code clears it.
 */
export function usePairing({ send, onNotice, gateway, clock, readGeneration }: PairingOptions): PairingState {
  const reqPrefix = useId();
  // Never reset: a close moves it on, so a reply sent before it matches no later run.
  const runs = useRef(0);
  const inFlight = useRef<number | null>(null);
  const [sending, setSending] = useState(false);
  const [pairing, setPairing] = useState<Pairing | null>(null);
  const [expired, setExpired] = useState(false);
  const [asked, setAsked] = useState(false);
  const [reasons, setReasons] = useState<string[]>([]);

  // The clock is read only while a code is held, and only as the model's word on it (`pairingEnd`):
  // the HUD re-renders once, when the code ends, never at each tick.
  const end = useSyncExternalStore(pairing === null ? NO_SUBSCRIPTION : clock.subscribe, () =>
    pairing === null ? null : pairingEnd(pairing, gateway, clock.now(), readGeneration()),
  );
  // A code no longer live is dropped at once (state adjusted while rendering, so no frame shows it).
  if (pairing !== null && end !== null) {
    setPairing(null);
    setExpired(end === "expired");
  }
  // Served no more: the next time it is on, the section asks for a code by itself again.
  const served = gateway !== null && remoteStage(gateway).kind === "on";
  if (!served && (asked || expired || reasons.length > 0)) {
    setAsked(false);
    setExpired(false);
    setReasons([]);
  }

  const dismiss = useCallback(() => {
    runs.current += 1;
    inFlight.current = null;
    setSending(false);
    setPairing(null);
    setExpired(false);
    setAsked(false);
    setReasons([]);
  }, []);

  const devices = gateway?.devices;
  const pair = useCallback(async (): Promise<void> => {
    if (inFlight.current !== null) {
      return;
    }
    runs.current += 1;
    const run = runs.current;
    inFlight.current = run;
    setSending(true);
    setAsked(true);
    setExpired(false);
    const before = new Set((devices ?? []).map(({ id }) => id));
    let refused: string[];
    // The engine replaces its code only when it answers ok: a refusal leaves the shown one live.
    let replaced = false;
    let code: Pairing | null = null;
    try {
      const reply = await send({ type: "gateway.pair", req: `${reqPrefix}-pair-${run}` });
      refused = reply.ok ? [] : replyError(reply).split("\n");
      replaced = reply.ok;
      if (reply.ok) {
        try {
          // The generation the reply came from: the store settles it in the view before it resolves.
          code = { ...pairResultOf(reply.result), before, generation: readGeneration() };
        } catch (error) {
          refused = [errorText(error)];
        }
      }
    } catch (error) {
      refused = [errorText(error)];
    }
    if (runs.current !== run) {
      // Settings closed while it was on its way: its code is not shown.
      return;
    }
    inFlight.current = null;
    setSending(false);
    setReasons(refused);
    if (replaced) {
      // A malformed answer still replaced the engine's code: the one shown no longer pairs.
      setPairing(code);
    }
    onNotice(refused.length === 0 ? null : `QR code not made: ${refused.join("; ")}`);
  }, [send, onNotice, reqPrefix, devices, readGeneration]);

  return useMemo(() => ({ pairing, expired, asked, sending, reasons, pair, dismiss }), [pairing, expired, asked, sending, reasons, pair, dismiss]);
}
