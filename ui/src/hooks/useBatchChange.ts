import { useCallback, useMemo } from "react";
import { sendDoc, type Send } from "../components/send";
import { inboxBatchSettings } from "../model/inboxDocs";
import type { BatchId } from "../protocol/generated/BatchId";
import type { NewItems } from "../protocol/generated/NewItems";
import { useSendLock } from "./useSendLock";

/** What one change of a batch sets (`inboxBatchSettings`): its rule for new Items, its close, a closed batch's Remove, or the Reviews batch's APPROVE n. */
export type BatchFields = { newItems?: NewItems; close?: boolean; dropQuestions?: boolean; remove?: boolean; approveLane?: boolean };

export type BatchChange = {
  /** Sends one `batchSettings` doc for `batch` (`what` names it in a failure's notice); one at a time per batch. */
  /** Sends the change; whether it went through. */
  change(batch: BatchId, fields: BatchFields, what: string): Promise<boolean>;
  /** Whether a change of `batch` is on its way: its controls are locked. */
  busy(batch: BatchId): boolean;
};

/**
 * A batch's changes (Ruling R19, issue #35): each acts at once, one `batchSettings` doc, never staged (this is no Settings
 * page), one at a time per batch whether it comes from the batch's menu over the hive or its report in the right column.
 * Nothing goes while the HUD cannot write; a change that went through calls `onSent`.
 */
export function useBatchChange({
  writable,
  send,
  now,
  onNotice,
  onSent,
}: {
  writable: boolean;
  send: Send;
  now(): number;
  onNotice(text: string | null): void;
  onSent(): void;
}): BatchChange {
  const lock = useSendLock();
  const change = useCallback(
    async (batch: BatchId, fields: BatchFields, what: string) => {
      if (!writable || !lock.start(batch)) {
        return false;
      }
      const sent = await sendDoc(send, inboxBatchSettings(batch, fields, now()), what, onNotice);
      lock.finish(batch);
      if (sent) {
        onSent();
      }
      return sent;
    },
    [writable, lock, send, now, onNotice, onSent],
  );
  return useMemo(() => ({ change, busy: lock.has }), [change, lock.has]);
}
