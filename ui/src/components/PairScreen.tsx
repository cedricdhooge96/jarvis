import { useCallback, useId, useState, useSyncExternalStore, type FormEvent, type ReactNode } from "react";
import {
  CONFIRM_NOTE,
  groupedCode,
  JOINING_LINE,
  PAGE_OUT_OF_DATE_TEXT,
  PAIR_TITLE,
  SCANNED_LINE,
  TYPE_THE_CODE_LINE,
  WAITING_LINE,
} from "../model/pairing";
import type { PairingPort } from "../transport/web";
import { Button } from "./ui/Button";
import { FactList } from "./ui/FactList";
import { Label } from "./ui/Label";
import { Pane } from "./ui/Pane";
import { ReloadButton } from "./ui/ReloadButton";
import { TextField } from "./ui/TextField";
import { Wordmark } from "./ui/Wordmark";

/** The pairing's view as a React value: the port is a `useSyncExternalStore` source, and its subscribe starts the join. */
function usePairingView(pairing: PairingPort) {
  const subscribe = useCallback((listener: () => void) => pairing.subscribePairing(listener), [pairing]);
  const read = useCallback(() => pairing.pairingView(), [pairing]);
  return useSyncExternalStore(subscribe, read);
}

export type PairGateProps = {
  pairing: PairingPort;
  /** The out-of-date screen's Reload; the browser's reload by default. */
  reload?: () => void;
  /** Where Jarvis is, for "Jarvis on": the page's own host name by default. */
  host?: string;
  children: ReactNode;
};

/**
 * A remote tab's way in (spec §5.3, Ruling RB-3; user-flow P6, board 7.5): the pair screen while the browser holds no
 * token, the HUD (`children`) once it does. First the tab tries to pair by itself (a line, no field); refused, it
 * shows the code that came with the QR code's address (Pair sends it, the code itself never shown) or the code field;
 * a code the gateway took waits for PAIR with the device's name; DENY or an ended code say so, with Try again. A
 * forgotten token (`4401`) brings the field back; a socket the gateway closed for another protocol (`4400`) says
 * reload, with the HUD banner's Reload (`ReloadButton`).
 */
export function PairGate({ pairing, reload, host = window.location.hostname, children }: PairGateProps) {
  const view = usePairingView(pairing);
  switch (view.kind) {
    case "linked":
      return children;
    case "joining":
      return (
        <PairFrame>
          <Pane as="div">
            <Pane.Note tone="muted" role="status">
              {JOINING_LINE}
            </Pane.Note>
          </Pane>
        </PairFrame>
      );
    case "scanned":
      return (
        <PairFrame>
          <Pane as="div" data-step="scanned">
            <Pane.Note tone="muted">{SCANNED_LINE}</Pane.Note>
            <FactList look="rows">
              <FactList.Item term="Jarvis on">{host}</FactList.Item>
            </FactList>
            {view.problem === null ? null : (
              <Pane.Note tone="danger" role="alert">
                {view.problem}
              </Pane.Note>
            )}
            <Button variant="primary" data-action="pair-scanned" disabled={view.sending} onClick={() => pairing.pairScanned()}>
              {view.sending ? "Pairing…" : "Pair"}
            </Button>
            <Pane.Note tone="muted">{CONFIRM_NOTE}</Pane.Note>
          </Pane>
        </PairFrame>
      );
    case "pairing":
      return (
        <PairFrame>
          <PairForm pairing={pairing} sending={view.sending} problem={view.problem} />
        </PairFrame>
      );
    case "asked":
      return (
        <PairFrame>
          <Pane as="div" data-step="asked">
            <FactList look="rows">
              <FactList.Item term="Device">{view.name}</FactList.Item>
              <FactList.Item term="Jarvis on">{host}</FactList.Item>
            </FactList>
            <Pane.Note tone="attention" role="status">
              {WAITING_LINE}
            </Pane.Note>
          </Pane>
        </PairFrame>
      );
    case "ended":
      return (
        <PairFrame>
          <Pane as="div" data-step="ended">
            <Pane.Note tone="danger" role="alert">
              {view.problem}
            </Pane.Note>
            <Pane.Actions>
              <Button variant="primary" data-action="try-again" onClick={() => pairing.tryAgain()}>
                Try again
              </Button>
            </Pane.Actions>
          </Pane>
        </PairFrame>
      );
    case "out-of-date":
      return (
        <PairFrame hudState="out-of-date">
          <Pane as="div">
            <Pane.Note tone="danger" role="alert">
              {PAGE_OUT_OF_DATE_TEXT}
            </Pane.Note>
            <Pane.Actions>
              <ReloadButton {...(reload ? { reload } : {})} />
            </Pane.Actions>
          </Pane>
        </PairFrame>
      );
  }
}

/** The pair screen's page: the name and its heading over its one pane. */
function PairFrame({ children, hudState }: { children: ReactNode; hudState?: string }) {
  const titleId = useId();
  return (
    <main className="mx-auto flex h-full max-w-md flex-col justify-center gap-4 overflow-y-auto px-4 py-6" aria-labelledby={titleId} data-view="pair" data-hud-state={hudState}>
      {/* Board 7.5's phone bar: the name, and "pair" at the line's end. */}
      <div className="flex items-baseline justify-between gap-4">
        <Wordmark />
        <Label>pair</Label>
      </div>
      <h1 className="font-display text-lg tracking-widest text-fg" id={titleId}>
        {PAIR_TITLE}
      </h1>
      {children}
    </main>
  );
}

type PairFormProps = { pairing: PairingPort; sending: boolean; problem: string | null };

/**
 * The code field, for a device that came with no code in its address (no camera, or a typed address). The typed text
 * stays after a refusal, so a typo is fixed rather than typed again; the transport checks its shape before any try
 * is spent.
 */
function PairForm({ pairing, sending, problem }: PairFormProps) {
  const [code, setCode] = useState("");

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    pairing.pair(code);
  }

  return (
    <Pane as="form" data-action="pair" onSubmit={submit}>
      {/* Mono, large and letter-spaced, in its two groups, as the code shows on the desktop. A space or a hyphen typed is fine: the transport drops it. */}
      <TextField
        label="Pairing code"
        look="code"
        placeholder="ABCD 2345"
        name="code"
        type="text"
        autoComplete="one-time-code"
        autoCapitalize="characters"
        value={code}
        onChange={(event) => setCode(groupedCode(event.target.value))}
        error={problem}
      />
      <Pane.Note tone="muted">{TYPE_THE_CODE_LINE}</Pane.Note>
      <Button variant="primary" type="submit" disabled={sending}>
        {sending ? "Pairing…" : "Pair"}
      </Button>
    </Pane>
  );
}
