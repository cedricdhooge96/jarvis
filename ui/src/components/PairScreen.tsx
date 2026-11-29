import { useCallback, useId, useState, useSyncExternalStore, type FormEvent, type ReactNode } from "react";
import { groupedCode, PAGE_OUT_OF_DATE_TEXT } from "../model/pairing";
import type { PairingPort } from "../transport/web";
import { Button } from "./ui/Button";
import { Pane } from "./ui/Pane";
import { ReloadButton } from "./ui/ReloadButton";
import { TextField } from "./ui/TextField";
import { Wordmark } from "./ui/Wordmark";

/** The pairing's view as a React value: the port is a `useSyncExternalStore` source. */
function usePairingView(pairing: PairingPort) {
  const subscribe = useCallback((listener: () => void) => pairing.subscribePairing(listener), [pairing]);
  const read = useCallback(() => pairing.pairingView(), [pairing]);
  return useSyncExternalStore(subscribe, read);
}

export type PairGateProps = {
  pairing: PairingPort;
  /** The out-of-date screen's Reload; the browser's reload by default. */
  reload?: () => void;
  children: ReactNode;
};

/**
 * A remote tab's way in (spec §5.3, Ruling RB-3): the pair screen while the browser holds no
 * token, the HUD (`children`) once it does. A forgotten token (`4401`) brings the screen back; a
 * pairing the gateway closed for another protocol (`4400`) says reload, with the HUD banner's
 * Reload (`ReloadButton`).
 */
export function PairGate({ pairing, reload, children }: PairGateProps) {
  const view = usePairingView(pairing);
  if (view.kind === "linked") {
    return children;
  }
  return (
    <PairFrame>
      {view.kind === "pairing" ? (
        <PairForm pairing={pairing} sending={view.sending} problem={view.problem} />
      ) : (
        <Pane as="div">
          <Pane.Note tone="danger" role="alert">
            {PAGE_OUT_OF_DATE_TEXT}
          </Pane.Note>
          <Pane.Actions>
            <ReloadButton {...(reload ? { reload } : {})} />
          </Pane.Actions>
        </Pane>
      )}
    </PairFrame>
  );
}

/** The pair screen's page: the name and its heading over its one pane. */
function PairFrame({ children }: { children: ReactNode }) {
  const titleId = useId();
  return (
    <main className="mx-auto flex h-full max-w-md flex-col justify-center gap-4 overflow-y-auto px-4 py-6" aria-labelledby={titleId} data-view="pair">
      <Wordmark />
      <h1 className="font-display text-lg tracking-widest text-fg" id={titleId}>
        Pair this browser
      </h1>
      {children}
    </main>
  );
}

type PairFormProps = { pairing: PairingPort; sending: boolean; problem: string | null };

/**
 * The code only: the device's name was given at home, where the code was made. The typed text
 * stays after a refusal, so a typo is fixed rather than typed again; the transport checks its
 * shape before any try is spent.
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
        autoCorrect="off"
        spellCheck={false}
        value={code}
        onChange={(event) => setCode(groupedCode(event.target.value))}
        error={problem}
      />
      <Pane.Note tone="muted">On the desktop, open Settings, then Gateway, and pair this device: type the code it shows.</Pane.Note>
      <Button variant="primary" type="submit" disabled={sending}>
        {sending ? "Pairing…" : "Pair"}
      </Button>
    </Pane>
  );
}
