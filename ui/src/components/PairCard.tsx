import { useId, useRef, useState, useSyncExternalStore } from "react";
import {
  ASK_ENDED,
  askCountdown,
  askedTime,
  askEvidence,
  askTitle,
  newlyPairedByItself,
  PAIR_CARD_HEAD,
  pairedByItselfLine,
  shownAsks,
} from "../model/pairing";
import type { GatewayView } from "../protocol/generated/GatewayView";
import type { PairingAskView } from "../protocol/generated/PairingAskView";
import type { Role } from "../model/role";
import type { Clock } from "../store/clock";
import { trySend, type Send } from "./send";
import { Button } from "./ui/Button";
import { Card } from "./ui/Card";
import { Pane } from "./ui/Pane";
import { Stack } from "./ui/Stack";

export type PairCardsProps = {
  /** The snapshot's gateway: its asks and its devices; null before the first snapshot. */
  gateway: GatewayView | null;
  /** The HUD's clock: an ask leaves at its end, a countdown ticks, a "paired by itself" line goes after 10 minutes. */
  clock: Clock;
  send: Send;
  /** Whether the HUD can write now: PAIR and DENY wait while it cannot. */
  writable: boolean;
  /** The desktop names a device that paired by itself (D15); a paired device shows the PAIR cards only. */
  role: Role;
};

/**
 * The PAIR cards above Needs you (board 7.5, D15), on the desktop and on a paired device (D4): one per **Pairing ask**
 * that still waits, oldest first, then a line for each device that paired by itself in the last 10 minutes (no card
 * comes for it; the desktop only, D15). Never modal and never focused (the 2026-11-12 card rules): a live region names
 * the newest ask, Tab and the pointer reach it, and a key the user types stays in its field. It reads the 1 Hz clock,
 * so a tick re-renders it alone. Settings shows the same cards under the QR code (`SettingsPairCards`).
 */
export function PairCards({ gateway, clock, send, writable, role }: PairCardsProps) {
  const now = useSyncExternalStore(clock.subscribe, clock.now);
  const asks = gateway === null ? [] : shownAsks(gateway.asks, now);
  const paired = gateway === null || role !== "desktop" ? [] : newlyPairedByItself(gateway.devices, now);
  const newest = asks.at(-1);
  return (
    <>
      {/* The live region names the newest ask only: the cards (their countdowns tick each second) stay out of it. */}
      <p role="status" className="sr-only" data-part="pair-announce">
        {newest === undefined ? "" : askTitle(newest)}
      </p>
      <AskCards asks={asks} now={now} send={send} writable={writable} />
      {paired.length === 0 ? null : (
        <Pane as="div" data-part="paired-by-itself">
          <Stack gap="tight">
            {paired.map((device) => (
              <Pane.Note key={device.id} tone="success">
                {pairedByItselfLine(device)}
              </Pane.Note>
            ))}
          </Stack>
        </Pane>
      )}
    </>
  );
}

export type SettingsPairCardsProps = Omit<PairCardsProps, "role">;

/**
 * The same PAIR cards in Settings › Remote HUD, under the QR code (Ruling P6-R6): Settings is a modal dialog, so the
 * HUD's cards behind it cannot be pressed while the user shows the phone the code. No live region (the HUD's mount
 * names the ask, so a screen reader hears it once) and no "paired by itself" line (the HUD's).
 */
export function SettingsPairCards({ gateway, clock, send, writable }: SettingsPairCardsProps) {
  const now = useSyncExternalStore(clock.subscribe, clock.now);
  const asks = gateway === null ? [] : shownAsks(gateway.asks, now);
  return <AskCards asks={asks} now={now} send={send} writable={writable} />;
}

/** One PAIR card per ask, in the order given. */
function AskCards({ asks, now, send, writable }: { asks: readonly PairingAskView[]; now: number; send: Send; writable: boolean }) {
  return asks.map((ask) => <PairCard key={ask.id} ask={ask} now={now} send={send} writable={writable} />);
}

type PairCardProps ={ ask: PairingAskView; now: number; send: Send; writable: boolean };

/**
 * One PAIR card (board 7.5's `.card.k-q`): gold, as a Question's, for the user acts; its head "Pair · a new device"
 * and "Asked 10:41", "<name> asks to pair.", where the code came from, the time left, and PAIR (filled gold) and DENY
 * (red), each a `gateway.answer`. A refusal stays on the card until the snapshot takes the ask away.
 */
export function PairCard({ ask, now, send, writable }: PairCardProps) {
  const reqPrefix = useId();
  const sends = useRef(0);
  const [sending, setSending] = useState(false);
  const [refusal, setRefusal] = useState<string | null>(null);

  async function answer(pair: boolean) {
    if (sending) {
      return;
    }
    sends.current += 1;
    setSending(true);
    const outcome = await trySend(send, { type: "gateway.answer", req: `${reqPrefix}-${sends.current}`, ask: ask.id, pair }, { not_found: ASK_ENDED });
    setSending(false);
    setRefusal(outcome.ok ? null : outcome.why);
  }

  const locked = sending || !writable;
  return (
    <Card kind="question" entering={false} waits data-part="pair-card" data-ask={ask.id}>
      <Card.Head label={PAIR_CARD_HEAD} time={askedTime(ask)} />
      <Card.Title>{askTitle(ask)}</Card.Title>
      <Card.Evidence>{askEvidence(ask, now)}</Card.Evidence>
      <Card.Note tone="attention">{askCountdown(ask, now)}</Card.Note>
      {refusal === null ? null : (
        <Pane.Note tone="danger" role="alert">
          {refusal}
        </Pane.Note>
      )}
      <Card.Actions>
        <Button variant="attention-primary" data-action="pair" disabled={locked} onClick={() => void answer(true)}>
          Pair
        </Button>
        <Button variant="danger" data-action="deny" disabled={locked} onClick={() => void answer(false)}>
          Deny
        </Button>
      </Card.Actions>
    </Card>
  );
}
