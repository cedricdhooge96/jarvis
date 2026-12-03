import { MAX_BYTES } from "../model/attachments";
import {
  endsThePairing,
  NOT_A_CODE,
  PAGE_OUT_OF_DATE_TEXT,
  PAIRING_UNANSWERED,
  pairCodeOfFragment,
  pairingCode,
  pairRefusalText,
  TOKEN_FORGOTTEN,
} from "../model/pairing";
import type { AssetMeta } from "../protocol/generated/AssetMeta";
import type { EngineStatus } from "../protocol/generated/EngineStatus";
import type { ErrorCode } from "../protocol/generated/ErrorCode";
import type { RelayFrame } from "../protocol/generated/RelayFrame";
import type { Reply } from "../protocol/generated/Reply";
import type { Request } from "../protocol/generated/Request";
import { PROTOCOL_VERSION } from "../protocol/version";
import { replyOf, type Transport } from "./transport";

/** Where the browser keeps its gateway token. */
export const TOKEN_KEY = "jarvisHud.gatewayToken";

/**
 * The waits before each reconnect after a lost connection, the last one repeated: a phone's
 * network comes back on its own time, and a wake (`wakeEvents`) cuts any of them short.
 */
export const RECONNECT_WAITS_MS = [500, 1_000, 2_000, 5_000, 10_000, 30_000] as const;

/**
 * A page hidden longer than this may come back to a socket the browser still calls open but
 * that is dead (a phone that slept, or moved from Wi-Fi to mobile data: the gateway's pings are
 * answered by the browser itself, so the page never sees them), so the wake retires it and
 * connects again. A shorter hide keeps it.
 */
export const SUSPECT_AFTER_HIDDEN_MS = 5_000;

/**
 * How long a sent request may go with nothing moving on its socket before the page retires the
 * socket as dead and connects again at once (Ruling RB-23). "Nothing moving": no message came,
 * and the browser's unsent bytes (`bufferedAmount`) did not fall, so an `asset.put` still going
 * out is never silence; its wait runs from its last bytes. Any message, a snapshot too, starts the
 * wait over: the gateway sends a socket's replies in order and closes one it cannot keep up with.
 */
export const REPLY_WAIT_MS = 10_000;

/**
 * The wait while an `asset.get` is owed, for every request then: its reply (up to 27 MB of
 * base64) comes as one message, which the page sees only once whole, and the gateway sends
 * nothing else meanwhile. The gateway cuts a send that stalls itself; this only bounds a dead
 * socket the browser still calls open.
 */
export const ASSET_REPLY_WAIT_MS = 120_000;

/**
 * How many `asset.get` requests go at once; the rest wait their turn. The gateway queues at most
 * 8 replies per socket and closes one that overruns it, and a card can hold ten attachments.
 */
export const ASSET_READS_AT_ONCE = 3;

/**
 * A socket younger than this is never retired by a wake: a phone's wake fires `visibilitychange`
 * and `online` together, and the second must not retire the socket the first just opened.
 */
export const FRESH_SOCKET_MS = 1_000;

/** The tab's `sessionStorage` mark that the page reloaded itself for a `4400`: set before the reload, cleared by the first healthy answer. */
export const RELOADED_KEY = "jarvisHud.reloadedFor4400";

/** The socket's close codes the HUD acts on (the plan's socket contract). */
const CLOSE_PROTOCOL = 4400;
const CLOSE_TOKEN = 4401;
const CLOSE_PAIRING_REFUSED = 4403;
/** The page's own close of a socket it retired; no server sends it. */
const CLOSE_RETIRED = 1000;

const TOKEN_SHAPE = /^[0-9a-fA-F]{64}$/;
const BASE64_CHUNK = 0x8000;

const STARTING: EngineStatus = { state: "starting", message: null, stderrTail: [] };
const READY: EngineStatus = { state: "ready", message: null, stderrTail: [] };
const LOST: EngineStatus = { state: "restarting", message: "The connection to Jarvis was lost; reconnecting.", stderrTail: [] };
/** `4401`: stopped, a state the store does not wait out, until the tab pairs again (`ready` on its socket's open). */
const UNPAIRED: EngineStatus = { state: "stopped", message: "This browser is no longer paired.", stderrTail: [] };
/** `4400`: the engine speaks another protocol than this page; only a reload brings the new HUD. */
const PAGE_OUT_OF_DATE: EngineStatus = { state: "out-of-date", message: PAGE_OUT_OF_DATE_TEXT, stderrTail: [] };

/** What one socket tells the transport. */
export type SocketHandlers = {
  open(): void;
  /** A text message; a binary one is never passed on. */
  message(text: string): void;
  close(code: number, reason: string): void;
};

/**
 * What the transport does with one socket: `close` is for one it retires itself; `buffered` is
 * its bytes not yet sent (`WebSocket.bufferedAmount`).
 */
export type SocketHandle = { send(text: string): void; close(): void; buffered(): number };

/** A moment the page may have a network again: the network came back, or the page came into view after `hiddenMs`. */
export type Wake = { kind: "online" } | { kind: "shown"; hiddenMs: number };

/** The part of `Storage` the token needs. */
export type TokenStorage = Pick<Storage, "getItem" | "setItem" | "removeItem">;

/** The page the transport runs in; the browser's by default (`browserEnvironment`), fakes in tests. */
export type WebEnvironment = {
  /** The socket's URL (`webSocketUrl`). */
  url: string;
  connect(url: string, handlers: SocketHandlers): SocketHandle;
  /** The page's `localStorage`, or null where reading it throws. */
  storage: TokenStorage | null;
  /** The tab's `sessionStorage` (the self-reload's mark), or null where reading it throws: then a `4400` never reloads. */
  session: TokenStorage | null;
  /** Reloads the page (`location.reload`). */
  reload(): void;
  /** Calls `listener` when the page may have a network again (`wakeEvents`); returns the unsubscribe. */
  onWake(listener: (wake: Wake) => void): () => void;
  /** The address's fragment (`#pair=<code>` from the QR code, D5), read once and taken out of the address bar (`takeFragment`). */
  takeFragment(): string;
};

/**
 * What the pair screen shows, else the HUD (`linked`). With no token the tab first tries to pair by itself
 * (`joining`, D3); refused (`not by itself`), it shows the code that came with the address (`scanned`: Pair sends it)
 * or the code field (`pairing`). A code the gateway took waits for PAIR (`asked`, with the device's name); DENY or
 * an ended code end it (`ended`: Try again). `out-of-date` is a socket the gateway closed for another protocol
 * (`4400`): only a reload helps.
 */
export type PairingView =
  | { kind: "linked" }
  | { kind: "joining" }
  | { kind: "scanned"; sending: boolean; problem: string | null }
  | { kind: "pairing"; sending: boolean; problem: string | null }
  | { kind: "asked"; name: string }
  | { kind: "ended"; problem: string }
  | { kind: "out-of-date" };

/** What the pair screen reads and does: a `useSyncExternalStore` source and the code's send. */
export interface PairingPort {
  /** The view; a subscribe starts the pairing (the join) when the tab holds no token. */
  pairingView(): PairingView;
  subscribePairing(listener: () => void): () => void;
  /** Sends the typed code, unless it cannot be one (then the view says why) or one is on its way. */
  pair(typed: string): void;
  /** Sends the code that came with the address (`scanned`), once the user pressed Pair. */
  pairScanned(): void;
  /** After DENY or an ended code (`ended`): the code field again. */
  tryAgain(): void;
}

/** One socket and what is known of it. */
type Connection = {
  handle: SocketHandle | null;
  open: boolean;
  /** A socket opened with a join or a code, until the gateway's `paired`. */
  pairing: boolean;
  /** A socket opened with a join (`{join: true}`): any refusal of it but `4400` shows the QR path. */
  joining: boolean;
  /** The gateway took its code and the device waits for PAIR (`asked`). */
  asked: boolean;
  /** Whether the gateway sent anything on it: then the back-off starts over. */
  answered: boolean;
  /** When it was made (`Date.now()`): a wake never retires a socket younger than `FRESH_SOCKET_MS`. */
  madeAt: number;
  /** When something last moved on it, while a request is owed: a send, a message, unsent bytes falling. */
  movedAt: number;
  /** Its unsent bytes when last looked at. */
  buffered: number;
  /** The check of an owed reply (`REPLY_WAIT_MS`); null while none is owed. */
  watch: ReturnType<typeof setTimeout> | null;
};

/** A request sent on the open socket, owed its reply. */
type Owed = { resolve: (reply: Reply) => void; type: Request["type"] };

/** Something waiting on the transport: settled once, or failed when the page can no longer link (`4400`, `4401`). */
type Waiting = { go: () => void; fail: (error: Error) => void };

/** The socket on the page's own origin: `wss:` when the page is `https:`. */
export function webSocketUrl(location: Pick<Location, "protocol" | "host">): string {
  return `${location.protocol === "https:" ? "wss:" : "ws:"}//${location.host}/ws`;
}

/**
 * The page coming into view (with how long it was hidden; 0 when no hide was seen) and the
 * network coming back: the two moments a phone wakes.
 */
export function wakeEvents(
  view: EventTarget & { readonly visibilityState: DocumentVisibilityState },
  network: EventTarget,
  now: () => number = Date.now,
): (listener: (wake: Wake) => void) => () => void {
  return (listener) => {
    let hiddenAt: number | null = null;
    const changed = () => {
      if (view.visibilityState === "visible") {
        listener({ kind: "shown", hiddenMs: hiddenAt === null ? 0 : now() - hiddenAt });
        hiddenAt = null;
      } else {
        hiddenAt ??= now();
      }
    };
    const online = () => listener({ kind: "online" });
    view.addEventListener("visibilitychange", changed);
    network.addEventListener("online", online);
    return () => {
      view.removeEventListener("visibilitychange", changed);
      network.removeEventListener("online", online);
    };
  };
}

/** `bytes` in base64, a chunk at a time, so a 20 MiB file never spreads into one call. */
export function base64Of(bytes: Uint8Array): string {
  let binary = "";
  for (let at = 0; at < bytes.length; at += BASE64_CHUNK) {
    binary += String.fromCharCode(...bytes.subarray(at, at + BASE64_CHUNK));
  }
  return btoa(binary);
}

/** The bytes of a base64 text. */
export function bytesOf(base64: string): Uint8Array<ArrayBuffer> {
  const binary = atob(base64);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index);
  }
  return bytes;
}

function browserSocket(url: string, handlers: SocketHandlers): SocketHandle {
  const socket = new WebSocket(url);
  socket.onopen = () => handlers.open();
  socket.onmessage = (event) => {
    if (typeof event.data === "string") {
      handlers.message(event.data);
    }
  };
  socket.onclose = (event) => handlers.close(event.code, event.reason);
  return { send: (text) => socket.send(text), close: () => socket.close(), buffered: () => socket.bufferedAmount };
}

function pageStorage(): TokenStorage | null {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

function tabStorage(): TokenStorage | null {
  try {
    return window.sessionStorage;
  } catch {
    return null;
  }
}

/**
 * The address's fragment, taken out of the address bar at once (`history.replaceState`, the page and its state kept):
 * the QR code's one-time code (D5) stays in no bookmark, no shared link and no later reload. The HUD has no fragment of
 * its own, so any fragment goes.
 */
export function takeFragment(
  location: Pick<Location, "hash" | "pathname" | "search">,
  history: Pick<History, "state" | "replaceState">,
): string {
  const fragment = location.hash;
  if (fragment !== "") {
    history.replaceState(history.state, "", `${location.pathname}${location.search}`);
  }
  return fragment;
}

/** The page's own origin, storage, wake events and fragment. */
export function browserEnvironment(): WebEnvironment {
  return {
    url: webSocketUrl(window.location),
    connect: browserSocket,
    storage: pageStorage(),
    session: tabStorage(),
    reload: () => window.location.reload(),
    onWake: wakeEvents(document, window),
    takeFragment: () => takeFragment(window.location, window.history),
  };
}

function validToken(value: unknown): string | null {
  return typeof value === "string" && TOKEN_SHAPE.test(value) ? value : null;
}

function refused(req: string, code: ErrorCode, message: string): Reply {
  return { req, ok: false, rev: 0, error: { code, message } };
}

/**
 * The transport in a plain browser, opened from the engine's gateway (spec §5.4): one WebSocket
 * to `/ws` on the page's own origin. It makes the frames the shell makes in the window: a new
 * engine generation per connection (`rev` compares within one), `ready` on open and
 * `restarting` on a close, and each pending send failed once with `engine_restarted`, stamped
 * with the generation that ended, so the store's one resend applies. A send while no socket is
 * open is refused the same way, at once: the transport never queues nor sends anything again.
 *
 * With no token the pair screen shows (`PairingPort`), and the tab tries once, at its start, to pair by itself
 * (`{join: true}`, D3); any refusal of it but `4400` (`4403 not by itself`, or `4401` from an engine that knows no
 * join) shows the QR path: the code that came with the address (read once, `takeFragment`), sent when the user
 * presses Pair, or the code field. A code goes as a socket's first message; `asked` means it waits for PAIR, and
 * the gateway's `paired` token is kept and that socket goes on. A sign-out or a `4401` never joins again: a reload
 * does. `4400` makes the page out of date (reload, no reconnect); `4401` forgets the token and stops
 * the engine status, so the store ends its waiters and nothing sent before is replayed once the
 * tab pairs again, as `forget()`, the user's own sign-out, does without a problem text; any other
 * close reconnects after `RECONNECT_WAITS_MS`, or at once when the page wakes. A request owed its
 * reply while nothing moves on the socket (`REPLY_WAIT_MS`) retires the socket and connects at
 * once. `getAsset` runs `ASSET_READS_AT_ONCE` at a time and tries once more after a reconnect.
 * There is never more than one socket. The token is never logged.
 */
export class WebTransport implements Transport, PairingPort {
  readonly #environment: WebEnvironment;
  readonly #listeners = new Set<(frame: RelayFrame) => void>();
  readonly #pairingListeners = new Set<() => void>();
  readonly #pending = new Map<string, Owed>();
  /** The `getAsset` calls waiting for a turn (`ASSET_READS_AT_ONCE`). */
  readonly #assetTurns: Waiting[] = [];
  /** The calls waiting for the next socket the gateway answers. */
  readonly #linkWaiters = new Set<Waiting>();
  #assetsAtOnce = 0;
  #token: string | null;
  #pairing: PairingView;
  #connection: Connection | null = null;
  #generation = 0;
  #status: EngineStatus = STARTING;
  #snapshot: RelayFrame | null = null;
  #started = false;
  #outOfDate = false;
  #attempt = 0;
  #timer: ReturnType<typeof setTimeout> | null = null;
  #assetReads = 0;
  /** The code that came with the address (`#pair=`), until it is sent and answered; never logged. */
  #scanned: string | null;

  constructor(environment: WebEnvironment = browserEnvironment()) {
    this.#environment = environment;
    let stored: string | null = null;
    try {
      stored = environment.storage?.getItem(TOKEN_KEY) ?? null;
    } catch {
      // Blocked storage: no token kept from an earlier visit.
    }
    this.#token = validToken(stored);
    // Read and taken out of the address bar at once, with a token too: a paired tab has no use for it.
    this.#scanned = pairCodeOfFragment(environment.takeFragment());
    this.#pairing = this.#token === null ? { kind: "joining" } : { kind: "linked" };
  }

  subscribe(onFrame: (frame: RelayFrame) => void): () => void {
    this.#listeners.add(onFrame);
    onFrame({ generation: this.#generation, frame: { kind: "engine", ...this.#status } });
    if (this.#snapshot) {
      onFrame(this.#snapshot);
    }
    this.#start();
    return () => {
      this.#listeners.delete(onFrame);
    };
  }

  send(request: Request): Promise<Reply> {
    const connection = this.#connection;
    if (!connection?.open || connection.pairing || !connection.handle) {
      return Promise.resolve(refused(request.req, "engine_restarted", "not connected to Jarvis"));
    }
    // An upload's fall since the last look counts before this send's bytes join the count.
    if (this.#pending.size === 0 || connection.handle.buffered() < connection.buffered) {
      connection.movedAt = Date.now();
    }
    const reply = new Promise<Reply>((resolve) => this.#pending.set(request.req, { resolve, type: request.type }));
    connection.handle.send(JSON.stringify(request));
    connection.buffered = connection.handle.buffered();
    this.#watch(connection);
    return reply;
  }

  putAsset(meta: AssetMeta, bytes: Uint8Array, req: string): Promise<Reply> {
    if (bytes.length > MAX_BYTES) {
      return Promise.resolve(refused(req, "too_large", "too_large"));
    }
    return this.send({ type: "asset.put", req, asset: meta, base64: base64Of(bytes) });
  }

  /**
   * Rejects with the refusal's code, as the shell's `asset_get` does. Waits its turn
   * (`ASSET_READS_AT_ONCE`); a read the connection lost is sent once more, under a new `req`, once
   * the next socket is answered (the store's one resend does not reach it: this is no store send).
   */
  getAsset(id: string): Promise<Blob> {
    const turn = this.#assetTurn();
    return turn === null ? this.#assetRead(id) : turn.then(() => this.#assetRead(id));
  }

  /** One read in its turn: sent at once (an async body runs up to its first `await`), once more after a lost connection. */
  async #assetRead(id: string): Promise<Blob> {
    let reply: Reply;
    try {
      reply = await this.#readAsset(id);
      if (reply.error?.code === "engine_restarted") {
        await this.#nextLink();
        reply = await this.#readAsset(id);
      }
    } finally {
      this.#assetTurnDone();
    }
    if (!reply.ok) {
      throw new Error(reply.error?.code ?? "io");
    }
    const { contentType, base64 } = (reply.result ?? {}) as Record<string, unknown>;
    if (typeof base64 !== "string") {
      throw new Error("protocol");
    }
    return new Blob([bytesOf(base64)], typeof contentType === "string" ? { type: contentType } : {});
  }

  #readAsset(id: string): Promise<Reply> {
    this.#assetReads += 1;
    return this.send({ type: "asset.get", req: `asset-get-${this.#assetReads}`, id });
  }

  /** Takes a free turn (null), or the promise of the next one. */
  #assetTurn(): Promise<void> | null {
    if (this.#assetsAtOnce < ASSET_READS_AT_ONCE) {
      this.#assetsAtOnce += 1;
      return null;
    }
    return new Promise((go, fail) => this.#assetTurns.push({ go, fail }));
  }

  /** A read ended: its turn goes to the next one waiting, else it is free. */
  #assetTurnDone(): void {
    const next = this.#assetTurns.shift();
    if (next) {
      next.go();
    } else {
      this.#assetsAtOnce -= 1;
    }
  }

  /** Settles once a socket the gateway answered is open (at once when one is); fails at once on an out-of-date page. */
  #nextLink(): Promise<void> {
    // Out of date, or with no token (`4401`): no socket comes on its own.
    if (this.#outOfDate || this.#token === null) {
      return Promise.reject(new Error("engine_restarted"));
    }
    const connection = this.#connection;
    if (connection?.open && connection.answered && !connection.pairing) {
      return Promise.resolve();
    }
    return new Promise((go, fail) => this.#linkWaiters.add({ go, fail }));
  }

  /** The page can no longer link on its own (`4400`, `4401`): what waits for a turn or a link fails, so no attachment hangs. */
  #endWaiting(): void {
    const ended = new Error("engine_restarted");
    for (const waiting of [...this.#assetTurns.splice(0), ...this.#linkWaiters]) {
      waiting.fail(ended);
    }
    this.#linkWaiters.clear();
  }

  /**
   * Checks an owed reply once the wait could have run out (`REPLY_WAIT_MS`, `ASSET_REPLY_WAIT_MS`
   * while an `asset.get` is owed): unsent bytes that fell since the last look count as movement;
   * with nothing moved for the whole wait the socket is retired and the page connects at once.
   */
  #watch(connection: Connection): void {
    if (connection.watch !== null) {
      clearTimeout(connection.watch);
      connection.watch = null;
    }
    if (connection !== this.#connection || this.#pending.size === 0) {
      return;
    }
    const now = Date.now();
    const buffered = connection.handle?.buffered() ?? 0;
    if (buffered < connection.buffered) {
      connection.movedAt = now;
    }
    connection.buffered = buffered;
    const wait = [...this.#pending.values()].some((owed) => owed.type === "asset.get") ? ASSET_REPLY_WAIT_MS : REPLY_WAIT_MS;
    const left = connection.movedAt + wait - now;
    if (left <= 0) {
      this.#retire(connection);
      this.#connect(this.#tokenMessage());
      return;
    }
    connection.watch = setTimeout(() => {
      connection.watch = null;
      this.#watch(connection);
    }, Math.min(left, REPLY_WAIT_MS));
  }

  pairingView(): PairingView {
    return this.#pairing;
  }

  /** The pair screen's subscribe starts the transport as the store's does: the HUD and its store come only once linked. */
  subscribePairing(listener: () => void): () => void {
    this.#pairingListeners.add(listener);
    this.#start();
    return () => {
      this.#pairingListeners.delete(listener);
    };
  }

  pair(typed: string): void {
    // An out-of-date page (`kind: "out-of-date"`) sends no code: only a reload brings a HUD the engine speaks to.
    // During the join (`joining`) nothing goes either: the field shows only once the join was refused.
    if (this.#pairing.kind !== "pairing" || this.#pairing.sending || this.#connection) {
      return;
    }
    const code = pairingCode(typed);
    if (code === null) {
      this.#setPairing({ kind: "pairing", sending: false, problem: NOT_A_CODE });
      return;
    }
    this.#setPairing({ kind: "pairing", sending: true, problem: null });
    this.#connect({ pair: code, protocol: PROTOCOL_VERSION });
  }

  pairScanned(): void {
    const code = this.#scanned;
    if (this.#pairing.kind !== "scanned" || this.#pairing.sending || this.#connection || code === null) {
      return;
    }
    this.#setPairing({ kind: "scanned", sending: true, problem: null });
    this.#connect({ pair: code, protocol: PROTOCOL_VERSION });
  }

  tryAgain(): void {
    if (this.#pairing.kind !== "ended") {
      return;
    }
    this.#scanned = null;
    this.#setPairing({ kind: "pairing", sending: false, problem: null });
  }

  /**
   * Signs this tab out on purpose (Settings' Remote HUD, spec §8): the socket closes and its
   * pending sends fail once, the reconnect timer is cleared, the stored token goes, the store's
   * waiters end, and the pair screen's code form shows with no problem text. Nothing reconnects:
   * only a new code pairs again. An out-of-date page (`4400`) forgets its token too but stays out
   * of date: no code links it until a reload.
   */
  forget(): void {
    if (this.#timer !== null) {
      clearTimeout(this.#timer);
      this.#timer = null;
    }
    const connection = this.#connection;
    if (connection) {
      connection.handle?.close();
      this.#drop(connection);
    }
    if (this.#outOfDate) {
      this.#forgetToken();
      this.#setPairing({ kind: "out-of-date" });
      this.#endWaiting();
      return;
    }
    this.#unpair(null);
  }

  #start(): void {
    if (this.#started) {
      return;
    }
    this.#started = true;
    this.#environment.onWake((wake) => this.#wake(wake));
    if (this.#token !== null) {
      this.#connect({ token: this.#token, protocol: PROTOCOL_VERSION });
    } else if (this.#pairing.kind === "joining") {
      this.#connect({ join: true, protocol: PROTOCOL_VERSION }, true);
    }
  }

  /**
   * A wake cuts a pending back-off short. With a socket there, the network coming back or a hide
   * past `SUSPECT_AFTER_HIDDEN_MS` retires it (the browser may still call a dead socket open) and
   * connects at once; a short hide, a socket younger than `FRESH_SOCKET_MS` and a pairing's socket
   * (its code would be lost) are kept. On the pair screen and after `4400` nothing is due.
   */
  #wake(wake: Wake): void {
    if (this.#timer !== null) {
      this.#connect(this.#tokenMessage());
      return;
    }
    const connection = this.#connection;
    const doubtful = wake.kind === "online" || wake.hiddenMs > SUSPECT_AFTER_HIDDEN_MS;
    if (!connection || connection.pairing || !doubtful || Date.now() - connection.madeAt < FRESH_SOCKET_MS) {
      return;
    }
    this.#retire(connection);
    this.#connect(this.#tokenMessage());
  }

  /**
   * Closes a socket the page gives up on, through the same path as a close the browser reports:
   * its pending sends fail once and the generation moves on. Its own close, when the browser
   * reports it later, is then an earlier connection's and changes nothing.
   */
  #retire(connection: Connection): void {
    connection.handle?.close();
    this.#closed(connection, CLOSE_RETIRED, "");
  }

  #tokenMessage(): unknown {
    return { token: this.#token, protocol: PROTOCOL_VERSION };
  }

  #connect(first: unknown, joining = false): void {
    if (this.#connection || this.#outOfDate) {
      return;
    }
    if (this.#timer !== null) {
      clearTimeout(this.#timer);
      this.#timer = null;
    }
    const now = Date.now();
    const connection: Connection = {
      handle: null,
      open: false,
      pairing: this.#token === null,
      joining,
      asked: false,
      answered: false,
      madeAt: now,
      movedAt: now,
      buffered: 0,
      watch: null,
    };
    this.#connection = connection;
    connection.handle = this.#environment.connect(this.#environment.url, {
      open: () => this.#opened(connection, first),
      message: (text) => this.#received(connection, text),
      close: (code, reason) => this.#closed(connection, code, reason),
    });
  }

  #opened(connection: Connection, first: unknown): void {
    if (connection !== this.#connection) {
      return;
    }
    connection.open = true;
    connection.handle?.send(JSON.stringify(first));
    this.#setStatus(READY);
  }

  #received(connection: Connection, text: string): void {
    if (connection !== this.#connection) {
      return;
    }
    let message: unknown;
    try {
      message = JSON.parse(text);
    } catch {
      return;
    }
    if (typeof message !== "object" || message === null) {
      return;
    }
    connection.movedAt = Date.now();
    const type = (message as { type?: unknown }).type;
    if (type === "paired" && connection.pairing) {
      const token = validToken((message as { token?: unknown }).token);
      if (token === null) {
        // No token this browser can keep: the pairing did not answer, and the user tries again.
        this.#retire(connection);
        return;
      }
      this.#keepToken(token);
      this.#scanned = null;
      connection.pairing = false;
      connection.joining = false;
      this.#answered(connection);
      this.#setPairing({ kind: "linked" });
    } else if (type === "asked" && connection.pairing && !connection.joining && !connection.asked) {
      // The gateway took the code: a Pairing ask, which waits for PAIR on the desktop or a paired device (D4, D15).
      const { name } = message as { name?: unknown };
      connection.asked = true;
      this.#answered(connection);
      this.#setPairing({ kind: "asked", name: typeof name === "string" ? name : "" });
    } else if ((type === "snapshot" || type === "reply") && !connection.pairing) {
      this.#answered(connection);
      this.#deliver({ generation: this.#generation, frame: { kind: "event", ...(message as object) } as RelayFrame["frame"] });
      this.#linked(connection);
    }
  }

  /** The gateway took this socket: the next lost connection waits the shortest time again. */
  #answered(connection: Connection): void {
    if (!connection.answered) {
      connection.answered = true;
      this.#attempt = 0;
      // The page and the engine speak one protocol: the self-reload (if any) helped, so a later update may reload again.
      try {
        this.#environment.session?.removeItem(RELOADED_KEY);
      } catch {
        // Blocked storage: no mark was kept either.
      }
    }
  }

  /**
   * A `4400`: the new build is on the same URL, so the page reloads itself once. The mark is set before the reload
   * and cleared by the first healthy answer; a `4400` with the mark still there (the reload did not help) or with no
   * storage to keep it (it would loop) returns false, and the overlay shows instead.
   */
  #reloadsItself(): boolean {
    const { session } = this.#environment;
    try {
      if (session === null || session.getItem(RELOADED_KEY) !== null) {
        return false;
      }
      session.setItem(RELOADED_KEY, "1");
    } catch {
      return false;
    }
    this.#environment.reload();
    return true;
  }

  /** A frame of the HUD came on this socket: what waited for a link goes on. */
  #linked(connection: Connection): void {
    if (connection !== this.#connection || this.#linkWaiters.size === 0) {
      return;
    }
    const waiting = [...this.#linkWaiters];
    this.#linkWaiters.clear();
    for (const waiter of waiting) {
      waiter.go();
    }
  }

  #closed(connection: Connection, code: number, reason: string): void {
    if (connection !== this.#connection) {
      return;
    }
    this.#drop(connection);
    if (code === CLOSE_PROTOCOL) {
      this.#outOfDate = true;
      if (this.#reloadsItself()) {
        // No overlay: the page is on its way to the new build. Nothing reconnects meanwhile.
        this.#endWaiting();
        return;
      }
      if (this.#pairing.kind !== "linked") {
        // The pair screen stands in for the HUD and its engine banner, so it says it, with Reload.
        this.#setPairing({ kind: "out-of-date" });
      }
      this.#setStatus(PAGE_OUT_OF_DATE);
      this.#endWaiting();
      return;
    }
    if (connection.joining) {
      // Not by itself (`4403 not by itself`; an engine before P6 Task 10 closes a join `4401`): the QR path, once.
      // A choice: a network drop during the join (`1006`) takes the QR path too, and the tab joins again only on a
      // reload, so no join is sent again behind the user's back (it would pair a signed-out tab by itself).
      this.#setStatus(LOST);
      this.#setPairing(this.#scanned === null ? { kind: "pairing", sending: false, problem: null } : { kind: "scanned", sending: false, problem: null });
      return;
    }
    if (code === CLOSE_TOKEN) {
      this.#unpair(TOKEN_FORGOTTEN);
      return;
    }
    this.#setStatus(LOST);
    if (connection.pairing) {
      this.#pairingClosed(connection, code, reason);
      return;
    }
    const wait = RECONNECT_WAITS_MS[Math.min(this.#attempt, RECONNECT_WAITS_MS.length - 1)];
    this.#attempt += 1;
    this.#timer = setTimeout(() => {
      this.#timer = null;
      this.#connect(this.#tokenMessage());
    }, wait);
  }

  /**
   * A code's socket closed before `paired`. A code is never sent again on its own: it has five tries in all, and a
   * refused one is spent, so the field shows with the refusal's words; DENY and an ended code (`endsThePairing`) end
   * the pairing (Try again), as an ask whose socket dropped does. A scanned code whose socket dropped before any
   * answer stays, for Pair once more.
   */
  #pairingClosed(connection: Connection, code: number, reason: string): void {
    if (code === CLOSE_PAIRING_REFUSED) {
      this.#scanned = null;
      const problem = pairRefusalText(reason);
      this.#setPairing(endsThePairing(reason) ? { kind: "ended", problem } : { kind: "pairing", sending: false, problem });
      return;
    }
    if (connection.asked) {
      this.#scanned = null;
      this.#setPairing({ kind: "ended", problem: PAIRING_UNANSWERED });
      return;
    }
    const kind = this.#pairing.kind === "scanned" ? "scanned" : "pairing";
    this.#setPairing({ kind, sending: false, problem: PAIRING_UNANSWERED });
  }

  /**
   * The current socket is gone: it is no longer the page's, its reply watch stops, each pending
   * send fails once with `engine_restarted` in the generation that ends, and the generation moves
   * on. A close the browser reports for it later is an earlier connection's and changes nothing.
   */
  #drop(connection: Connection): void {
    this.#connection = null;
    if (connection.watch !== null) {
      clearTimeout(connection.watch);
      connection.watch = null;
    }
    for (const req of [...this.#pending.keys()]) {
      this.#deliver({
        generation: this.#generation,
        frame: { kind: "event", type: "reply", ...refused(req, "engine_restarted", "the connection to Jarvis was lost") },
      });
    }
    this.#generation += 1;
  }

  /**
   * The tab is no longer paired: the token goes, the pair screen's code form shows with `problem`,
   * and the engine status stops, terminal for the store, which ends every waiter (those waiting for
   * their one resend too), so nothing sent before is replayed once the tab pairs again.
   */
  #unpair(problem: string | null): void {
    this.#forgetToken();
    this.#setPairing({ kind: "pairing", sending: false, problem });
    this.#setStatus(UNPAIRED);
    this.#endWaiting();
  }

  #keepToken(token: string): void {
    this.#token = token;
    try {
      this.#environment.storage?.setItem(TOKEN_KEY, token);
    } catch {
      // Blocked storage: the token lasts this session only.
    }
  }

  #forgetToken(): void {
    this.#token = null;
    try {
      this.#environment.storage?.removeItem(TOKEN_KEY);
    } catch {
      // Blocked storage held nothing.
    }
  }

  #setPairing(view: PairingView): void {
    this.#pairing = view;
    for (const listener of this.#pairingListeners) {
      listener();
    }
  }

  #setStatus(status: EngineStatus): void {
    this.#status = status;
    this.#deliver({ generation: this.#generation, frame: { kind: "engine", ...status } });
  }

  #deliver(frame: RelayFrame): void {
    const payload = frame.frame;
    if (payload.kind === "event" && payload.type === "snapshot") {
      this.#snapshot = frame;
    }
    for (const listener of this.#listeners) {
      listener(frame);
    }
    if (payload.kind === "event" && payload.type === "reply" && payload.req !== null) {
      const owed = this.#pending.get(payload.req);
      if (owed) {
        this.#pending.delete(payload.req);
        owed.resolve(replyOf(payload));
      }
    }
  }
}
