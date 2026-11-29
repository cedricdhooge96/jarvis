import { createAudioPlayer, type AudioPlayer } from "./audio/player";
import { replyError } from "./components/send";
import type { Assets } from "./model/attachments";
import { openQuestions } from "./model/question";
import type { Reply } from "./protocol/generated/Reply";
import type { Clock } from "./store/clock";
import { createMotion, type MotionStore } from "./store/motion";
import { createQuestionAlert, type QuestionAlert } from "./store/alert";
import { pumpEvents, type EventConsumer, type PageEnvironment } from "./store/pump";
import { createStore, type HudStore } from "./store/store";
import type { ShellApi } from "./transport/shell";
import { assetRecordOf, type Transport } from "./transport/transport";

/** Everything the HUD runs on, created once at startup, outside React. */
export type HudRuntime = {
  store: HudStore;
  clock: Clock;
  motion: MotionStore;
  player: AudioPlayer;
  /** The desktop's shell; null in a remote tab (the role fact, Ruling RB-11). */
  shell: ShellApi | null;
  /** A remote tab's count of new Questions for its banner; null on the desktop, which notifies. */
  alert: QuestionAlert | null;
  /** The components' only path to the asset store. */
  assets: Assets;
  /** A remote tab's sign-out (`WebTransport.forget`); null on the desktop, which has no pairing. */
  onForget: (() => void) | null;
  /** Stops the event pump and the store's transport subscription (tests). */
  stop(): void;
};

export type HudParts = {
  transport: Transport;
  clock: Clock;
  /** The desktop's shell, or null in a remote tab. */
  shell: ShellApi | null;
  player?: AudioPlayer;
  page?: PageEnvironment;
  /** A remote tab's sign-out; none on the desktop. */
  onForget?: (() => void) | null;
};

/** A refused asset request as the error the upload reports ("Attachment not uploaded: <why>"). */
function refusal(reply: Reply): Error {
  return new Error(replyError(reply));
}

/**
 * The asset port over the transport: an upload goes straight to the engine (`putAsset`, under a
 * `req` of its own, as each asset id is new), a delete through the store's `send` like any frame,
 * and a read returns the bare bytes, which the caller types (`Attachments`).
 */
function assetsOver(transport: Transport, store: HudStore): Assets {
  return {
    async put(meta, bytes) {
      const reply = await transport.putAsset(meta, bytes, `asset-put-${meta.id}`);
      if (!reply.ok) {
        throw refusal(reply);
      }
      return assetRecordOf(reply.result);
    },
    async remove(id) {
      const reply = await store.send({ type: "asset.delete", req: `asset-delete-${id}`, id });
      if (!reply.ok) {
        throw refusal(reply);
      }
    },
    get: (id) => transport.getAsset(id),
  };
}

/**
 * Creates the store over `transport` and wires its transition events, drained in the same task
 * as the snapshot that made them (`pumpEvents`), to the motion slice and the audio player, and
 * in a remote tab (no shell) to its in-page alert, which stands in for the desktop's
 * notifications. Nothing here runs inside React, so StrictMode's double renders and effects
 * never move a cell twice or say a line twice.
 */
export function startHud({ transport, clock, shell, player = createAudioPlayer(), page, onForget = null }: HudParts): HudRuntime {
  const store = createStore(transport, { now: () => clock.now() });
  const motion = createMotion();
  const alert = shell === null ? createQuestionAlert() : null;
  const consumers: EventConsumer[] = [
    // A flip or a card entering is for a page someone sees; the voice is not.
    { whileHidden: false, consume: (events) => motion.note(events) },
    { whileHidden: true, consume: (events, view) => void player.consume(events, view.snapshot) },
  ];
  if (alert) {
    // A Question asked while the phone's tab was hidden still waits when it shows again.
    consumers.push({
      whileHidden: true,
      consume: (events, view) => alert.note(events, view.snapshot ? openQuestions(view.snapshot).size : 0),
    });
  }
  const stopPump = pumpEvents(store, consumers, page);
  function stop() {
    stopPump();
    store.stop();
  }
  return { store, clock, motion, player, shell, alert, assets: assetsOver(transport, store), onForget, stop };
}
