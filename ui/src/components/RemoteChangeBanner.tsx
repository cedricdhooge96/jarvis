import { useId, useRef, useState } from "react";
import { changeNotice, REVOKE_CHANGE_DETAIL } from "../model/remoteChanges";
import type { RemoteChange } from "../protocol/generated/RemoteChange";
import { sendWithNotice, type Send } from "./send";
import { Banner } from "./ui/Banner";
import { Button } from "./ui/Button";
import { ConfirmDialog } from "./ui/ConfirmDialog";

export type RemoteChangeBannerProps = {
  /** The open changes, newest first (`openChanges`): the banner shows the newest and counts the others. */
  changes: readonly RemoteChange[];
  send: Send;
  /** The HUD's notice: a refused Revoke or Keep says so there. */
  onNotice(text: string | null): void;
};

/**
 * The desktop's notice of a paired device's change of what runs (issue #10): gold, as the user decides on it (board 0.1:
 * the colour says who acts), "Checks changed from Pixel 9.", with Revoke, which asks first and then ends the device's
 * access (`gateway.revoke`: its notices close, and the engine undoes every change it made since pairing, unless the
 * setting changed again since; its confirm says so, `REVOKE_CHANGE_DETAIL`), and Keep (`gateway.keep`: this notice closes).
 * One change at a time, the newest, with how many more wait; the HUD's one banner slot holds it (`shownBanner`).
 */
export function RemoteChangeBanner({ changes, send, onNotice }: RemoteChangeBannerProps) {
  const reqPrefix = useId();
  const sends = useRef(0);
  const [asking, setAsking] = useState<RemoteChange | null>(null);
  const [sending, setSending] = useState(false);
  const revokeRef = useRef<HTMLButtonElement>(null);
  const [newest] = changes;
  if (newest === undefined) {
    return null;
  }
  const { text, more } = changeNotice(changes);

  async function act(what: "Revoke" | "Keep", change: RemoteChange) {
    sends.current += 1;
    const req = `${reqPrefix}-${sends.current}`;
    setSending(true);
    await sendWithNotice(send, what === "Revoke" ? { type: "gateway.revoke", req, device: change.device } : { type: "gateway.keep", req, change: change.doc }, what, onNotice);
    setSending(false);
  }

  return (
    <Banner as="div" tone="attention" place="hud" role="alert" data-testid="remote-change">
      <Banner.Row>
        <p className="min-w-0 flex-1">
          <span data-part="remote-change-text">{text}</span>
          {more === null ? null : <span data-part="remote-change-more">{` ${more}`}</span>}
        </p>
        <Button ref={revokeRef} variant="danger" data-action="revoke-change-device" aria-disabled={sending || undefined} onClick={() => !sending && setAsking(newest)}>
          Revoke
        </Button>
        <Button data-action="keep-change" aria-disabled={sending || undefined} onClick={() => !sending && void act("Keep", newest)}>
          Keep
        </Button>
      </Banner.Row>
      <ConfirmDialog
        open={asking !== null}
        title={`Revoke ${asking?.name ?? newest.name}?`}
        detail={REVOKE_CHANGE_DETAIL}
        confirmLabel="Revoke"
        tone="danger"
        onConfirm={() => {
          const change = asking;
          setAsking(null);
          if (change !== null) {
            void act("Revoke", change);
          }
        }}
        onCancel={() => setAsking(null)}
        returnFocus={revokeRef}
        data-part="revoke-change-dialog"
      />
    </Banner>
  );
}
