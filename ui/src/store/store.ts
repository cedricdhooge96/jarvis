import type { EngineState } from "../protocol/generated/EngineState";
import type { EngineStatus } from "../protocol/generated/EngineStatus";
import type { RelayFrame } from "../protocol/generated/RelayFrame";
import type { Reply } from "../protocol/generated/Reply";
import type { Request } from "../protocol/generated/Request";
import type { SnapshotFrame } from "../protocol/generated/SnapshotFrame";
import { replyOf, type Transport } from "../transport/transport";
import { transitions, wentOffline, type TransitionEvent } from "./transitions";

/**
 * What the HUD renders from: the engine generation, the `rev` watermark within it (0 until
 * the generation's first snapshot), the newest snapshot (kept across a restart until the new
 * generation's arrives), when that snapshot arrived, and the shell's engine status.
 */
export type StoreView = {
  generation: number;
  rev: number;
  snapshot: SnapshotFrame | null;
  /** When the store took `snapshot`, in ms on its clock; null before the first. Offline, it is the last data. */
  snapshotAt: number | null;
  engine: EngineStatus;
};

export interface HudStore {
  /** The current view; the same object until a frame changes it (`useSyncExternalStore`). */
  getSnapshot(): StoreView;
  subscribe(listener: () => void): () => void;
  /** The transition events of the snapshots since the last drain, oldest first. */
  drainEvents(): TransitionEvent[];
  /**
   * Sends a request and settles with its reply once the view holds what the reply is valid
   * at: the reply arrived and `view.rev >= reply.rev` in the reply's generation, or a newer
   * generation has its first snapshot. A refusal settles at once (it committed nothing). On
   * `engine_restarted` the request is resent once, after the next generation's first
   * snapshot; a second `engine_restarted` settles with that reply. Rejects when the
   * transport itself fails, and with `EngineUnavailableError` when the engine reaches a
   * terminal state (`stopped`, `out-of-date`) first, or is in one already
   * (then nothing is sent).
   */
  send(request: Request): Promise<Reply>;
  /**
   * Stops listening to the transport: a later frame moves no view and notifies no listener
   * (`HudRuntime.stop`). A send already pending still settles on a refusal or a transport
   * error; only an accepted send waiting for its rev never settles (teardown only: production
   * never calls stop).
   */
  stop(): void;
}

export type StoreOptions = {
  /** The instant `transitions` runs at; the wall clock by default. */
  now?: () => number;
};

/**
 * A pending `send` ended because the engine reached a state it does not leave by itself
 * (`stopped`, `out-of-date`): only the user's Restart brings it back, so no reply will come.
 */
export class EngineUnavailableError extends Error {
  override readonly name = "EngineUnavailableError";
  constructor(readonly state: EngineState) {
    super(`the engine is ${state}`);
  }
}

const TERMINAL_STATES: ReadonlySet<EngineState> = new Set<EngineState>(["stopped", "out-of-date"]);

/** Where a reply came from: a channel frame names its engine's generation; a transport's own refusal does not. */
type Source = { frame: number } | "transport";

type Received = { reply: Reply; generation: number; beforeBaseline: boolean };

type Waiter = {
  readonly request: Request;
  readonly resolve: (reply: Reply) => void;
  readonly reject: (error: unknown) => void;
  attempt: number;
  /** Whether the current attempt's reply was taken (it can come by frame and by promise). */
  answered: boolean;
  sentGeneration: number;
  /** Whether the view held a snapshot of `sentGeneration` when the attempt was sent. */
  sentBaselined: boolean;
  resent: boolean;
  received: Received | null;
  /** Resend once a generation newer than this one has its first snapshot. */
  resendAfter: number | null;
};

const STARTING: EngineStatus = { state: "starting", message: null, stderrTail: [] };

/** The HUD's one external store, fed by the transport; created once, outside React. */
export function createStore(transport: Transport, options: StoreOptions = {}): HudStore {
  const now = options.now ?? Date.now;
  const listeners = new Set<() => void>();
  const waiters = new Map<string, Waiter>();
  let events: TransitionEvent[] = [];
  let view: StoreView = { generation: 0, rev: 0, snapshot: null, snapshotAt: null, engine: STARTING };
  /** Whether the view holds a snapshot of its own generation. */
  let baselined = false;

  function publish(next: StoreView): void {
    view = next;
    for (const listener of listeners) {
      listener();
    }
  }

  function onFrame({ generation, frame }: RelayFrame): void {
    if (generation < view.generation) {
      return;
    }
    let next = view;
    if (generation > view.generation) {
      next = { ...next, generation, rev: 0 };
      baselined = false;
    }
    if (frame.kind === "engine") {
      const { state, message, stderrTail } = frame;
      next = { ...next, engine: { state, message, stderrTail } };
    } else if (frame.type === "snapshot") {
      const { rev, engineVersion, state, inbox, hosts, hostCandidates, sshAliases, firstLaunch, github, gateway, classes, flows, myDefaults, repos, strips, itemViews, batchViews, reports, holds, callHolds, resources } = frame;
      if (!baselined || rev > next.rev) {
        const snapshot: SnapshotFrame = { rev, engineVersion, state, inbox, hosts, hostCandidates, ...(sshAliases && { sshAliases }), ...(firstLaunch && { firstLaunch }), github, gateway, classes, flows, myDefaults, repos, strips, itemViews, batchViews, reports, holds, ...(callHolds && { callHolds }), ...(resources && { resources }) };
        const at = now();
        events.push(...transitions(next.snapshot, snapshot, at));
        next = { ...next, rev, snapshot, snapshotAt: at };
        baselined = true;
      }
    }
    if (next !== view) {
      events.push(...wentOffline(view, next));
      publish(next);
    }
    if (frame.kind === "engine" && TERMINAL_STATES.has(frame.state)) {
      endAll(new EngineUnavailableError(frame.state));
      return;
    }
    if (frame.kind === "event" && frame.type === "reply" && frame.req !== null) {
      const waiter = waiters.get(frame.req);
      if (waiter) {
        take(waiter, waiter.attempt, replyOf(frame), { frame: generation });
      }
    }
    for (const waiter of [...waiters.values()]) {
      resendIfDue(waiter);
      settleIfHeld(waiter);
    }
  }

  function dispatch(waiter: Waiter): void {
    waiter.attempt += 1;
    waiter.answered = false;
    waiter.received = null;
    waiter.sentGeneration = view.generation;
    waiter.sentBaselined = baselined;
    const attempt = waiter.attempt;
    transport.send(waiter.request).then(
      // A reply the channel already delivered is taken by `onFrame`; this one is for
      // replies a transport makes itself (a refused invoke).
      (reply) => {
        take(waiter, attempt, reply, "transport");
      },
      (error: unknown) => {
        if (waiter.attempt === attempt && waiters.get(waiter.request.req) === waiter) {
          end(waiter, error);
        }
      },
    );
  }

  function take(waiter: Waiter, attempt: number, reply: Reply, source: Source): void {
    if (attempt !== waiter.attempt || waiter.answered || waiters.get(waiter.request.req) !== waiter) {
      return;
    }
    waiter.answered = true;
    if (reply.error?.code === "engine_restarted") {
      if (waiter.resent) {
        settle(waiter, reply);
        return;
      }
      waiter.resendAfter = failedGeneration(waiter, source);
      resendIfDue(waiter);
      return;
    }
    const generation = source === "transport" ? view.generation : source.frame;
    if (!reply.ok) {
      settle(waiter, reply);
      return;
    }
    waiter.received = { reply, generation, beforeBaseline: generation === view.generation && !baselined };
    settleIfHeld(waiter);
  }

  /**
   * The generation whose engine the request failed in; the resend waits for a newer one's
   * first snapshot. A frame names it (never older than the one the request was sent in). A
   * transport's own refusal names none, so it is judged by the view at dispatch: sent before
   * that generation's first snapshot, the request never reached its engine, and that
   * generation's first snapshot is the one to wait for.
   */
  function failedGeneration(waiter: Waiter, source: Source): number {
    if (source !== "transport") {
      return Math.max(source.frame, waiter.sentGeneration);
    }
    return waiter.sentBaselined ? waiter.sentGeneration : waiter.sentGeneration - 1;
  }

  function resendIfDue(waiter: Waiter): void {
    if (waiter.resendAfter !== null && baselined && view.generation > waiter.resendAfter) {
      waiter.resendAfter = null;
      waiter.resent = true;
      dispatch(waiter);
    }
  }

  function settleIfHeld(waiter: Waiter): void {
    const received = waiter.received;
    if (received === null || !baselined) {
      return;
    }
    if (view.generation > received.generation || received.beforeBaseline || view.rev >= received.reply.rev) {
      settle(waiter, received.reply);
    }
  }

  function settle(waiter: Waiter, reply: Reply): void {
    waiters.delete(waiter.request.req);
    waiter.resolve(reply);
  }

  function end(waiter: Waiter, error: unknown): void {
    waiters.delete(waiter.request.req);
    waiter.reject(error);
  }

  /** Ends every pending send, those waiting for a resend included. */
  function endAll(error: EngineUnavailableError): void {
    for (const waiter of [...waiters.values()]) {
      end(waiter, error);
    }
  }

  const unsubscribe = transport.subscribe(onFrame);

  return {
    getSnapshot: () => view,
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    drainEvents() {
      const drained = events;
      events = [];
      return drained;
    },
    send(request) {
      if (waiters.has(request.req)) {
        return Promise.reject(new Error(`a request ${request.req} is already in flight`));
      }
      // A terminal engine answers nothing until the user acts, so the request is not sent.
      if (TERMINAL_STATES.has(view.engine.state)) {
        return Promise.reject(new EngineUnavailableError(view.engine.state));
      }
      return new Promise<Reply>((resolve, reject) => {
        const waiter: Waiter = {
          request,
          resolve,
          reject,
          attempt: 0,
          answered: false,
          sentGeneration: view.generation,
          sentBaselined: baselined,
          resent: false,
          received: null,
          resendAfter: null,
        };
        waiters.set(request.req, waiter);
        dispatch(waiter);
      });
    },
    stop: unsubscribe,
  };
}
