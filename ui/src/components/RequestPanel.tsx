import { useAssets } from "../hooks/useAttach";
import { useSendLock } from "../hooks/useSendLock";
import { clockTime } from "../model/time";
import { mayWithdraw, requestRepoLink } from "../model/request";
import type { StoredRequest } from "../model/types";
import { Attachments } from "./Attachments";
import { History } from "./History";
import { sendWithNotice, type Send } from "./send";
import { Button } from "./ui/Button";
import { Pane } from "./ui/Pane";
import { TextLink } from "./ui/TextLink";

/** The panel's one send. */
const WITHDRAWING = "withdraw";

export type RequestPanelProps = {
  request: StoredRequest;
  /** Whether the HUD can write to Jarvis. */
  writable: boolean;
  send: Send;
  onNotice(text: string | null): void;
  /** The request doc is gone: the panel's selection ends. */
  onWithdrawn(): void;
};

/**
 * The selected request's panel: `REQUEST · <status>`, its
 * state and why, the text, the files it carries, the repository link, its history, and Withdraw
 * while Jarvis has not taken it, or Dismiss once Jarvis rejected it.
 */
export function RequestPanel({ request, writable, send, onNotice, onWithdrawn }: RequestPanelProps) {
  const lock = useSendLock();
  const assets = useAssets();
  const isRejected = request.status === "rejected";
  const repoLink = requestRepoLink(request);

  async function withdraw() {
    if (!lock.start(WITHDRAWING)) {
      return;
    }
    const isGone = await sendWithNotice(send, { type: "inbox.withdraw", req: `withdraw-${request.id}`, id: request.id }, "Withdraw", onNotice, {
      taken: "Jarvis has taken the request",
    });
    lock.finish(WITHDRAWING);
    if (isGone) {
      onWithdrawn();
    }
  }

  return (
    <Pane aria-label="Request">
      <Pane.Label>{`REQUEST · ${request.status}`}</Pane.Label>
      {isRejected ? (
        <Pane.Status tone="danger" word="REJECTED" detail={request.note} />
      ) : request.status === "noted" ? (
        <Pane.Status tone="muted" word="NOTED" detail={request.note} />
      ) : (
        <Pane.Status tone="muted" word="PENDING" detail="waits for Jarvis" />
      )}
      <p>{request.text}</p>
      <Attachments items={request.attachments} getAsset={assets.get} />
      {repoLink ? (
        <div className="flex flex-wrap gap-1.5">
          <TextLink href={repoLink.url}>{repoLink.label}</TextLink>
        </div>
      ) : null}
      <History lines={[{ time: clockTime(request.createdAt), line: "Requested" }]} />
      {mayWithdraw(request) ? (
        <Pane.Actions>
          <Button
            data-action="delete-request"
            data-request={request.id}
            disabled={!writable || lock.has(WITHDRAWING)}
            onClick={() => void withdraw()}
          >
            {isRejected || request.status === "noted" ? "Dismiss" : "Withdraw"}
          </Button>
        </Pane.Actions>
      ) : null}
    </Pane>
  );
}
