import type { KeyboardEvent } from "react";
import { flushSync } from "react-dom";
import { useAttach } from "../hooks/useAttach";
import type { Drafts } from "../hooks/useDrafts";
import type { SendLock } from "../hooks/useSendLock";
import { inboxMessage } from "../model/inboxDocs";
import type { ItemId } from "../protocol/generated/ItemId";
import { sendDoc, type Send } from "./send";
import { TextForm } from "./TextForm";
import { Button } from "./ui/Button";

/** One composer at a time, in the selected Item's panel. */
const COMPOSER_ID = "message-composer";
const TOGGLE_ID = "message-toggle";
const FIELD_ID = "message-text";

type OpenState = {
  /** Whether the composer is open: the viewer's, across Items and reloads (Hud keeps it). */
  open: boolean;
  onOpenChange(open: boolean): void;
};

/**
 * Opens or shuts the composer and moves the focus: to the field
 * once it shows, back to the toggle once it is shut. The state is committed first, as a hidden
 * field takes no focus.
 */
function setOpen(onOpenChange: OpenState["onOpenChange"], open: boolean): void {
  flushSync(() => onOpenChange(open));
  document.getElementById(open ? FIELD_ID : TOGGLE_ID)?.focus();
}

/** Esc in the composer or on its toggle shuts it; Esc elsewhere leaves it open. */
function shutOnEscape({ open, onOpenChange }: OpenState) {
  return (event: KeyboardEvent) => {
    if (event.key === "Escape" && open) {
      setOpen(onOpenChange, false);
    }
  };
}

export type MessageComposerToggleProps = OpenState & {
  /** The Item's agent ("gh-101"). */
  agent: string;
};

/**
 * "Message the agent", the first of the Item panel's commands (board 5.14, P3 Task 17, Ruling R29): a disclosure button
 * in the plain look, compact as the row's others, that opens the composer under the row; its name says the agent.
 */
function MessageComposerToggle({ agent, open, onOpenChange }: MessageComposerToggleProps) {
  return (
    <Button
      size="compact"
      id={TOGGLE_ID}
      data-action="toggle-message"
      data-agent={agent}
      aria-expanded={open}
      aria-controls={COMPOSER_ID}
      onClick={() => setOpen(onOpenChange, !open)}
      onKeyDown={shutOnEscape({ open, onOpenChange })}
    >
      Message the agent
    </Button>
  );
}

export type MessageComposerProps = OpenState & {
  itemId: ItemId;
  /** The Item's agent ("gh-101"). */
  agent: string;
  send: Send;
  /** The message drafts per Item, held in Hud. */
  drafts: Drafts;
  /** The Items whose message is on its way, held in Hud. */
  sending: SendLock;
  /** The clock a message is stamped with. */
  now(): number;
  onNotice(text: string | null): void;
  /** A message went through: Jarvis says so. */
  onSent(): void;
};

/**
 * The message composer under the Item panel's commands (board 5.14): hidden until its toggle opens it, so it costs no height when idle. Send uploads
 * the chosen files, writes a `message` doc for the Item's agent and shuts the composer; the draft
 * and the files stay until then, across a shut composer, another Item and an engine restart.
 */
function MessageComposerRoot({ itemId, agent, open, onOpenChange, send, drafts, sending, now, onNotice, onSent }: MessageComposerProps) {
  const attach = useAttach(`message:${itemId}`);

  async function sendMessage(text: string) {
    if (!sending.start(itemId)) {
      return;
    }
    let isSent = false;
    try {
      const attachments = await attach.upload();
      if (attachments !== null) {
        const doc = inboxMessage({ item: itemId, text, attachments, now: now() });
        isSent = await sendDoc(send, doc, "Message", onNotice);
      }
    } finally {
      sending.finish(itemId);
    }
    if (isSent) {
      drafts.clear(itemId);
      attach.clear();
      setOpen(onOpenChange, false);
      onSent();
    }
  }

  return (
    <div className="pb-1" id={COMPOSER_ID} hidden={!open} onKeyDown={shutOnEscape({ open, onOpenChange })}>
      <TextForm
        hooks={{ "data-action": "send-message", "data-item": itemId }}
        id={FIELD_ID}
        label={`Message ${agent}`}
        placeholder={`What should ${agent} know?`}
        clipId="attach-message"
        emptyError="Type a message to send the attachments"
        value={drafts.get(itemId) ?? ""}
        disabled={sending.has(itemId) || attach.isUploading}
        attach={attach}
        onChange={(text) => drafts.set(itemId, text)}
        onSend={(text) => void sendMessage(text)}
      />
    </div>
  );
}

/** The composer box (`MessageComposer`) and its toggle, the Item panel's first command (`MessageComposer.Toggle`). */
export const MessageComposer = Object.assign(MessageComposerRoot, { Toggle: MessageComposerToggle });
