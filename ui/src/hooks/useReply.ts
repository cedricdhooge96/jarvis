import { useCallback } from "react";
import { sendDoc, type Send } from "../components/send";
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { QuestionId } from "../protocol/generated/QuestionId";
import type { SendLock } from "./useSendLock";

export type Reply = {
  /** A reply is on its way: the card's controls are locked. */
  isSending: boolean;
  /**
   * Writes `doc`, the user's reply to a Question, unless one is already on its way (one press,
   * one doc). Resolves whether it went through; a refusal is in the banner as "<what> not sent".
   * Once it went through, `onSent` runs in place of the hook's `onAnswered` (a reply that leaves
   * the Question open, such as "I need to clarify").
   */
  reply(what: string, doc: () => InboxDoc, onSent?: () => void): Promise<boolean>;
};

/**
 * One Question card's reply: an answer, a dismiss or an approval. The lock is the HUD's, keyed by
 * the Question, so a card that leaves the column while its reply is on
 * its way (another Item selected) comes back locked and cannot write the reply twice.
 */
export function useReply({
  lock,
  id: questionId,
  send,
  onNotice,
  onAnswered,
}: {
  lock: SendLock;
  id: QuestionId;
  send: Send;
  onNotice(text: string | null): void;
  onAnswered(): void;
}): Reply {
  const { start, finish } = lock;
  const reply = useCallback(
    async (what: string, docOf: () => InboxDoc, onSent: () => void = onAnswered) => {
      if (!start(questionId)) {
        return false;
      }
      try {
        const sent = await sendDoc(send, docOf(), what, onNotice);
        if (sent) {
          onSent();
        }
        return sent;
      } finally {
        finish(questionId);
      }
    },
    [start, finish, questionId, send, onNotice, onAnswered],
  );
  return { isSending: lock.has(questionId), reply };
}
