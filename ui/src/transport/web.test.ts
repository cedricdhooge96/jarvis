import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import inboxApprovalJson from "../../../fixtures/samples/inbox-approval.json";
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { RelayFrame } from "../protocol/generated/RelayFrame";
import type { Request } from "../protocol/generated/Request";
import { PROTOCOL_VERSION } from "../protocol/version";
import { NOT_A_CODE, PAGE_OUT_OF_DATE_TEXT, PAIRING_UNANSWERED, pairRefusalText, TOKEN_FORGOTTEN } from "../model/pairing";
import { createStore, EngineUnavailableError } from "../store/store";
import { GATEWAY_OFF } from "./fixture";
import {
  ASSET_READS_AT_ONCE,
  ASSET_REPLY_WAIT_MS,
  base64Of,
  bytesOf,
  FRESH_SOCKET_MS,
  RECONNECT_WAITS_MS,
  RELOADED_KEY,
  REPLY_WAIT_MS,
  SUSPECT_AFTER_HIDDEN_MS,
  takeFragment,
  TOKEN_KEY,
  wakeEvents,
  WebTransport,
  webSocketUrl,
  type SocketHandlers,
  type TokenStorage,
  type Wake,
} from "./web";

const TOKEN = "a".repeat(64);
const OTHER_TOKEN = "b".repeat(64);
const URL = "wss://desk.example.ts.net/ws";

/** One socket the transport opened: what it sent, and the server's side of it. */
class FakeSocket {
  readonly sent: string[] = [];
  closed = false;
  /** The bytes the browser still holds to send (`WebSocket.bufferedAmount`). */
  bufferedAmount = 0;
  constructor(
    readonly url: string,
    readonly handlers: SocketHandlers,
  ) {}

  send(text: string): void {
    this.sent.push(text);
  }

  /** What the transport sent, parsed. */
  get messages(): unknown[] {
    return this.sent.map((text) => JSON.parse(text) as unknown);
  }

  /** The requests sent after the first message, parsed. */
  get requests(): Request[] {
    return this.messages.slice(1) as Request[];
  }

  open(): void {
    this.handlers.open();
  }

  push(message: unknown): void {
    this.handlers.message(JSON.stringify(message));
  }

  /** The server side closes it, or the browser reports it closed (late, maybe, after the page closed it). */
  close(code: number, reason = ""): void {
    this.closed = true;
    this.handlers.close(code, reason);
  }

  /** Whether the page closed it itself (`SocketHandle.close`). */
  closedByPage = false;
}

/** A wake from a hide too short to doubt the socket. */
const SHORT_WAKE: Wake = { kind: "shown", hiddenMs: 0 };

/** The page around the transport: its sockets, its storage and its wake events. */
function fakePage(
  stored: string | null = TOKEN,
  storage: "ok" | "blocked" = "ok",
  fragment = "",
  /** The tab's session: `marked` (the default) is a page the self-reload already ran for, so a 4400 shows the overlay. */
  session: "unmarked" | "marked" | "blocked" = "marked",
) {
  /** How many times the transport reloaded the page. */
  const reloads = { count: 0 };
  const marks = new Map<string, string>();
  if (session === "marked") {
    marks.set(RELOADED_KEY, "1");
  }
  const sessionStore: TokenStorage | null =
    session === "blocked"
      ? null
      : { getItem: (key) => marks.get(key) ?? null, setItem: (key, value) => void marks.set(key, value), removeItem: (key) => void marks.delete(key) };
  const sockets: FakeSocket[] = [];
  /** How many times the transport read the address's fragment. */
  const fragmentReads = { count: 0 };
  const kept = new Map<string, string>();
  if (stored !== null) {
    kept.set(TOKEN_KEY, stored);
  }
  const blocked = (): never => {
    throw new Error("SecurityError");
  };
  const tokens: TokenStorage =
    storage === "ok"
      ? {
          getItem: (key) => kept.get(key) ?? null,
          setItem: (key, value) => void kept.set(key, value),
          removeItem: (key) => void kept.delete(key),
        }
      : { getItem: blocked, setItem: blocked, removeItem: blocked };
  const wakeListeners = new Set<(wake: Wake) => void>();
  const transport = new WebTransport({
    url: URL,
    connect(url, handlers) {
      const socket = new FakeSocket(url, handlers);
      sockets.push(socket);
      return {
        send: (text) => socket.send(text),
        close: () => {
          socket.closedByPage = true;
        },
        buffered: () => socket.bufferedAmount,
      };
    },
    storage: tokens,
    session: sessionStore,
    reload: () => void (reloads.count += 1),
    takeFragment() {
      fragmentReads.count += 1;
      return fragment;
    },
    onWake(listener) {
      wakeListeners.add(listener);
      return () => wakeListeners.delete(listener);
    },
  });
  return {
    transport,
    sockets,
    kept,
    marks,
    reloads,
    fragmentReads,
    /** The gateway refuses the tab's join (`4403 not by itself`): the QR path shows. */
    refuseJoin() {
      const socket = sockets.at(-1);
      if (!socket) {
        throw new Error("no join socket opened");
      }
      socket.open();
      socket.close(4403, "not by itself");
    },
    wake(wake: Wake = SHORT_WAKE) {
      for (const listener of wakeListeners) {
        listener(wake);
      }
    },
    /** The newest socket; fails when there is none. */
    get socket(): FakeSocket {
      const socket = sockets.at(-1);
      if (!socket) {
        throw new Error("no socket opened");
      }
      return socket;
    },
    get live(): FakeSocket[] {
      return sockets.filter((socket) => !socket.closed && !socket.closedByPage);
    },
  };
}

function snapshot(rev: number) {
  return {
    type: "snapshot",
    rev,
    engineVersion: "0.4.0",
    state: { run: null, items: {}, questions: {} },
    inbox: [],
    hosts: [],
    hostCandidates: [],
    github: { state: "ok" },
    gateway: GATEWAY_OFF,
  };
}

const withdraw: Request = { type: "inbox.withdraw", req: "w1", id: "inbox-1" };

/** A pressed Allow: the approval doc the HUD adds. */
const allow: Request = { type: "inbox.add", req: "allow-1", id: "1793353560000-approval-ab12", doc: inboxApprovalJson as InboxDoc };

function frames(transport: WebTransport): RelayFrame[] {
  const seen: RelayFrame[] = [];
  transport.subscribe((frame) => seen.push(frame));
  return seen;
}

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

describe("webSocketUrl", () => {
  test("the socket is the page's own host at /ws, secure when the page is", () => {
    expect(webSocketUrl({ protocol: "https:", host: "desk.example.ts.net" })).toBe("wss://desk.example.ts.net/ws");
    expect(webSocketUrl({ protocol: "http:", host: "127.0.0.1:18765" })).toBe("ws://127.0.0.1:18765/ws");
  });
});

describe("connecting with a token", () => {
  test("the first message is the token and the protocol, and the open is a ready status", () => {
    const page = fakePage();
    const seen = frames(page.transport);

    expect(page.sockets).toHaveLength(1);
    expect(page.socket.url).toBe(URL);
    page.socket.open();

    expect(page.socket.messages).toEqual([{ token: TOKEN, protocol: PROTOCOL_VERSION }]);
    expect(seen.at(-1)).toEqual({ generation: 0, frame: { kind: "engine", state: "ready", message: null, stderrTail: [] } });
    expect(page.transport.pairingView()).toEqual({ kind: "linked" });
  });

  test("snapshot and reply frames reach every subscriber, and a send settles with its reply", async () => {
    const page = fakePage();
    const seen = frames(page.transport);
    page.socket.open();

    page.socket.push(snapshot(4));
    const reply = page.transport.send(withdraw);
    expect(page.socket.requests).toEqual([withdraw]);
    page.socket.push({ type: "reply", req: "w1", ok: true, rev: 5 });

    await expect(reply).resolves.toEqual({ req: "w1", ok: true, rev: 5 });
    expect(seen.map(({ generation, frame }) => [generation, frame.kind === "event" ? frame.type : frame.state])).toEqual([
      [0, "starting"],
      [0, "ready"],
      [0, "snapshot"],
      [0, "reply"],
    ]);
  });

  test("a message that is no frame is passed over", () => {
    const page = fakePage();
    const seen = frames(page.transport);
    page.socket.open();
    page.socket.handlers.message("not json");
    page.socket.push({ type: "notify", question: "q1", title: "t" });
    expect(seen).toHaveLength(2);
  });

  test("a late subscriber gets the current status, then the current snapshot", () => {
    const page = fakePage();
    frames(page.transport);
    page.socket.open();
    page.socket.push(snapshot(7));

    const late = frames(page.transport);
    expect(late.map(({ frame }) => (frame.kind === "event" ? frame.type : frame.state))).toEqual(["ready", "snapshot"]);
    expect(page.sockets).toHaveLength(1);
  });
});

describe("a closed socket", () => {
  test("fails each pending send once with engine_restarted, stamped with the ending generation, then moves the generation on", async () => {
    const page = fakePage();
    const seen = frames(page.transport);
    page.socket.open();
    const pending = page.transport.send(withdraw);

    page.socket.close(1006);

    await expect(pending).resolves.toMatchObject({ req: "w1", ok: false, rev: 0, error: { code: "engine_restarted" } });
    const after = seen.slice(2);
    expect(after).toEqual([
      { generation: 0, frame: expect.objectContaining({ kind: "event", type: "reply", req: "w1", ok: false, rev: 0 }) as unknown },
      {
        generation: 1,
        frame: { kind: "engine", state: "restarting", message: "The connection to Jarvis was lost; reconnecting.", stderrTail: [] },
      },
    ]);
  });

  test("a send while no socket is open is refused at once and sent nowhere", async () => {
    const page = fakePage();
    frames(page.transport);
    page.socket.open();
    page.socket.close(1006);

    await expect(page.transport.send(withdraw)).resolves.toMatchObject({ ok: false, rev: 0, error: { code: "engine_restarted" } });
    expect(page.sockets.flatMap((socket) => socket.requests)).toEqual([]);
  });

  test("each connect is a new generation", () => {
    const page = fakePage();
    const seen = frames(page.transport);
    page.socket.open();
    page.socket.close(1006);
    vi.advanceTimersByTime(RECONNECT_WAITS_MS[0]);
    page.socket.open();
    page.socket.push(snapshot(1));

    expect(seen.at(-1)).toMatchObject({ generation: 1, frame: { type: "snapshot", rev: 1 } });
  });

  test("reconnects with back-off, the waits growing to their cap, and a server that answers starts them over", () => {
    const page = fakePage();
    frames(page.transport);
    page.socket.open();
    page.socket.close(1006);

    for (const wait of [...RECONNECT_WAITS_MS, RECONNECT_WAITS_MS.at(-1) ?? 0]) {
      const before = page.sockets.length;
      vi.advanceTimersByTime(wait - 1);
      expect(page.sockets).toHaveLength(before);
      vi.advanceTimersByTime(1);
      expect(page.sockets).toHaveLength(before + 1);
      page.socket.close(1006);
    }

    vi.advanceTimersByTime(RECONNECT_WAITS_MS.at(-1) ?? 0);
    page.socket.open();
    page.socket.push(snapshot(1));
    page.socket.close(1006);
    vi.advanceTimersByTime(RECONNECT_WAITS_MS[0]);
    expect(page.live).toHaveLength(1);
  });

  test("a wake connects at once during a back-off, and never opens a second socket", () => {
    const page = fakePage();
    frames(page.transport);
    page.socket.open();
    page.socket.close(1006);
    vi.advanceTimersByTime(RECONNECT_WAITS_MS[0]);
    page.socket.close(1006);
    expect(page.sockets).toHaveLength(2);

    page.wake();
    expect(page.sockets).toHaveLength(3);
    page.wake();
    vi.advanceTimersByTime(60_000);
    expect(page.sockets).toHaveLength(3);

    page.socket.open();
    page.wake();
    expect(page.sockets).toHaveLength(3);
  });

  test("a socket closed late by an earlier connection changes nothing", () => {
    const page = fakePage();
    const seen = frames(page.transport);
    const first = page.socket;
    first.open();
    first.close(1006);
    page.wake();
    page.socket.open();
    const count = seen.length;

    first.handlers.close(1006, "");
    first.handlers.message(JSON.stringify(snapshot(9)));

    expect(seen).toHaveLength(count);
    expect(page.live).toHaveLength(1);
  });
});

describe("the store over the web transport", () => {
  test("a restarted engine's lower rev is taken, and the pending send is resent once on the new socket (Review Focus 3)", async () => {
    const page = fakePage();
    const store = createStore(page.transport);
    page.socket.open();
    page.socket.push(snapshot(50));
    const settled = store.send(withdraw);
    const first = page.socket;
    expect(first.requests).toEqual([withdraw]);

    first.close(1006);
    vi.advanceTimersByTime(RECONNECT_WAITS_MS[0]);
    const second = page.socket;
    second.open();
    expect(second.requests).toEqual([]);
    second.push(snapshot(3));

    expect(store.getSnapshot()).toMatchObject({ generation: 1, rev: 3 });
    await vi.waitFor(() => expect(second.requests).toEqual([withdraw]));
    second.push({ type: "reply", req: "w1", ok: true, rev: 3 });
    await expect(settled).resolves.toEqual({ req: "w1", ok: true, rev: 3 });
    expect(second.requests).toEqual([withdraw]);
  });

  test("a phone that wakes reconnects once, and its request goes out once (Review Focus 5)", async () => {
    const page = fakePage();
    const store = createStore(page.transport);
    page.socket.open();
    page.socket.push(snapshot(10));
    const settled = store.send(withdraw);

    page.socket.close(1006);
    page.wake({ kind: "shown", hiddenMs: 60_000 });
    page.wake({ kind: "online" });
    expect(page.sockets).toHaveLength(2);
    page.socket.open();
    page.socket.push(snapshot(1));
    await vi.waitFor(() => expect(page.socket.requests).toEqual([withdraw]));
    page.socket.push({ type: "reply", req: "w1", ok: true, rev: 1 });
    await settled;

    vi.advanceTimersByTime(60_000);
    expect(page.sockets).toHaveLength(2);
    expect(page.sockets.flatMap((socket) => socket.requests)).toEqual([withdraw, withdraw]);
  });
});

describe("a wake that may find a dead socket the browser still calls open", () => {
  /** A store over an open socket that has lived past `FRESH_SOCKET_MS`, with a send in flight on it. */
  function sleptWithASend() {
    const page = fakePage();
    const store = createStore(page.transport);
    const first = page.socket;
    first.open();
    first.push(snapshot(10));
    vi.advanceTimersByTime(60_000);
    const settled = store.send(withdraw);
    expect(first.requests).toEqual([withdraw]);
    return { page, store, first, settled };
  }

  test("the network coming back retires the socket: one new socket, the old one's late close ignored, the request sent once on it", async () => {
    const { page, store, first, settled } = sleptWithASend();

    // A phone's wake fires both, together.
    page.wake({ kind: "online" });
    page.wake({ kind: "shown", hiddenMs: 60_000 });

    expect(first.closedByPage).toBe(true);
    expect(page.sockets).toHaveLength(2);
    expect(store.getSnapshot().generation).toBe(1);
    first.close(1006);
    const second = page.socket;
    second.open();
    second.push(snapshot(1));
    await vi.waitFor(() => expect(second.requests).toEqual([withdraw]));
    second.push({ type: "reply", req: "w1", ok: true, rev: 1 });
    await expect(settled).resolves.toMatchObject({ ok: true });

    vi.advanceTimersByTime(60_000);
    expect(page.sockets).toHaveLength(2);
    expect(page.live).toEqual([second]);
    expect(second.requests).toEqual([withdraw]);
  });

  test("coming into view after a long hide retires the socket too", () => {
    const { page, first } = sleptWithASend();
    page.wake({ kind: "shown", hiddenMs: SUSPECT_AFTER_HIDDEN_MS + 1 });
    expect(first.closedByPage).toBe(true);
    expect(page.sockets).toHaveLength(2);
  });

  test("a short hide keeps the socket", () => {
    const { page, first } = sleptWithASend();
    page.wake({ kind: "shown", hiddenMs: SUSPECT_AFTER_HIDDEN_MS });
    expect(first.closedByPage).toBe(false);
    expect(page.sockets).toHaveLength(1);
  });

  test("a socket younger than FRESH_SOCKET_MS is kept: the wake that made it fired twice", () => {
    const page = fakePage();
    frames(page.transport);
    page.socket.open();
    vi.advanceTimersByTime(FRESH_SOCKET_MS - 1);
    page.wake({ kind: "online" });
    expect(page.sockets).toHaveLength(1);
  });

  test("a socket on its way to a pairing is kept, so its code is not lost", () => {
    const page = fakePage(null);
    frames(page.transport);
    page.refuseJoin();
    page.transport.pair("7K3MQR9X");
    page.socket.open();
    vi.advanceTimersByTime(60_000);
    page.wake({ kind: "online" });
    expect(page.socket.closedByPage).toBe(false);
    expect(page.sockets).toHaveLength(2);
  });

  test("an out-of-date page stays closed", () => {
    const page = fakePage();
    frames(page.transport);
    page.socket.open();
    page.socket.close(4400);
    page.wake({ kind: "online" });
    expect(page.sockets).toHaveLength(1);
  });
});

describe("a sent request that gets no reply (Ruling RB-23)", () => {
  /** A store over an open socket past `FRESH_SOCKET_MS`, its first snapshot in. */
  function linked() {
    const page = fakePage();
    const store = createStore(page.transport);
    page.socket.open();
    page.socket.push(snapshot(10));
    vi.advanceTimersByTime(60_000);
    return { page, store, first: page.socket };
  }

  test("a dead socket the browser still calls open is retired: one new socket at once, the Allow sent once more, one reply", async () => {
    const { page, store, first } = linked();
    const settled = store.send(allow);
    expect(first.requests).toEqual([allow]);

    vi.advanceTimersByTime(REPLY_WAIT_MS - 1);
    expect(first.closedByPage).toBe(false);
    vi.advanceTimersByTime(1);

    expect(first.closedByPage).toBe(true);
    expect(page.sockets).toHaveLength(2);
    const second = page.socket;
    second.open();
    second.push(snapshot(1));
    await vi.waitFor(() => expect(second.requests).toEqual([allow]));
    second.push({ type: "reply", req: allow.req, ok: true, rev: 1 });
    await expect(settled).resolves.toEqual({ req: allow.req, ok: true, rev: 1 });

    vi.advanceTimersByTime(600_000);
    expect(page.sockets).toHaveLength(2);
    expect(page.sockets.flatMap((socket) => socket.requests)).toEqual([allow, allow]);
  });

  test("a reply in time keeps the socket", async () => {
    const { page, store, first } = linked();
    const settled = store.send(allow);
    vi.advanceTimersByTime(REPLY_WAIT_MS - 1);
    first.push({ type: "reply", req: allow.req, ok: true, rev: 10 });
    await settled;

    vi.advanceTimersByTime(600_000);
    expect(page.sockets).toHaveLength(1);
    expect(first.closedByPage).toBe(false);
  });

  test("any frame from the socket starts the wait over: a slow reply behind snapshots is not a dead socket", () => {
    const { page, store, first } = linked();
    void store.send(allow);
    for (let rev = 11; rev < 20; rev += 1) {
      vi.advanceTimersByTime(REPLY_WAIT_MS - 1);
      first.push(snapshot(rev));
    }
    expect(page.sockets).toHaveLength(1);
  });

  test("an asset.put still going out is no silence: the wait runs from the last bytes the browser sent", async () => {
    const { page } = linked();
    const first = page.socket;
    // The browser holds the frame's bytes from its `send` on.
    first.bufferedAmount = 10_000_000;
    const put = page.transport.putAsset({ id: "a1", name: "big.png", contentType: "image/png" }, new Uint8Array(3), "put-1");
    for (let step = 0; step < 10; step += 1) {
      vi.advanceTimersByTime(REPLY_WAIT_MS / 2);
      first.bufferedAmount -= 1_000_000;
    }
    expect(first.closedByPage).toBe(false);
    first.push({ type: "reply", req: "put-1", ok: true, rev: 11 });
    await expect(put).resolves.toMatchObject({ ok: true });
    expect(page.sockets).toHaveLength(1);
  });

  test("a request sent late in a wait during an upload keeps the upload's progress: the socket is not retired mid-put", () => {
    const { page, store } = linked();
    const first = page.socket;
    first.bufferedAmount = 10_000_000;
    void page.transport.putAsset({ id: "a1", name: "big.png", contentType: "image/png" }, new Uint8Array(3), "put-1");
    vi.advanceTimersByTime(REPLY_WAIT_MS - 100);
    // The upload went on meanwhile; the Allow's own bytes join what is left.
    first.bufferedAmount = 5_000_000;
    void store.send(allow);
    first.bufferedAmount = 5_000_100;

    vi.advanceTimersByTime(100);

    expect(first.closedByPage).toBe(false);
    expect(page.sockets).toHaveLength(1);
  });

  test("an asset.put whose bytes stop going out is a dead socket", () => {
    const { page } = linked();
    const first = page.socket;
    first.bufferedAmount = 10_000_000;
    void page.transport.putAsset({ id: "a1", name: "big.png", contentType: "image/png" }, new Uint8Array(3), "put-1");

    vi.advanceTimersByTime(REPLY_WAIT_MS);

    expect(first.closedByPage).toBe(true);
    expect(page.sockets).toHaveLength(2);
  });

  test("while an asset.get is owed, every request waits ASSET_REPLY_WAIT_MS: its reply comes as one message, and the gateway answers nothing else meanwhile", () => {
    const { page, store, first } = linked();
    void page.transport.getAsset("a1.png");
    void store.send(allow);

    vi.advanceTimersByTime(ASSET_REPLY_WAIT_MS - 1);
    expect(first.closedByPage).toBe(false);
    vi.advanceTimersByTime(1);

    expect(first.closedByPage).toBe(true);
    expect(page.sockets).toHaveLength(2);
  });

  test("no request owed, no wait: an idle socket is never retired", () => {
    const { page, first } = linked();
    vi.advanceTimersByTime(600_000);
    expect(first.closedByPage).toBe(false);
    expect(page.sockets).toHaveLength(1);
  });
});

describe("wakeEvents", () => {
  test("the page coming into view says how long it was hidden, the network coming back wakes it, going out of view does not", () => {
    const view = Object.assign(new EventTarget(), { visibilityState: "visible" as DocumentVisibilityState });
    const network = new EventTarget();
    let now = 1_000;
    const woke = vi.fn();
    const stop = wakeEvents(view, network, () => now)(woke);

    view.visibilityState = "hidden";
    view.dispatchEvent(new Event("visibilitychange"));
    expect(woke).toHaveBeenCalledTimes(0);
    now += 7_000;
    view.visibilityState = "visible";
    view.dispatchEvent(new Event("visibilitychange"));
    network.dispatchEvent(new Event("online"));
    expect(woke.mock.calls).toEqual([[{ kind: "shown", hiddenMs: 7_000 }], [{ kind: "online" }]]);

    stop();
    network.dispatchEvent(new Event("online"));
    expect(woke).toHaveBeenCalledTimes(2);
  });

  test("a show with no hide seen before it counts no hide", () => {
    const view = Object.assign(new EventTarget(), { visibilityState: "visible" as DocumentVisibilityState });
    const woke = vi.fn();
    wakeEvents(view, new EventTarget(), () => 5_000)(woke);
    view.dispatchEvent(new Event("visibilitychange"));
    expect(woke.mock.calls).toEqual([[{ kind: "shown", hiddenMs: 0 }]]);
  });
});

describe("4400 reloads the page by itself, once", () => {
  test("the first 4400 marks the tab and reloads, with no overlay", () => {
    const page = fakePage(TOKEN, "ok", "", "unmarked");
    const seen = frames(page.transport);
    page.socket.open();
    page.socket.close(4400, "reload");
    expect(page.reloads.count).toBe(1);
    expect(page.marks.get(RELOADED_KEY)).toBe("1");
    expect(seen.some((relay) => relay.frame.kind === "engine" && relay.frame.state === "out-of-date")).toBe(false);
    page.wake();
    expect(page.sockets).toHaveLength(1);
  });

  test("a 4400 after the self-reload shows the overlay and does not reload again", () => {
    const page = fakePage(TOKEN, "ok", "", "marked");
    const seen = frames(page.transport);
    page.socket.open();
    page.socket.close(4400, "reload");
    expect(page.reloads.count).toBe(0);
    expect(seen.at(-1)?.frame).toMatchObject({ kind: "engine", state: "out-of-date" });
  });

  test("a healthy connection after the reload clears the mark, so a later update reloads again", () => {
    const page = fakePage(TOKEN, "ok", "", "marked");
    frames(page.transport);
    page.socket.open();
    page.socket.push(snapshot(1));
    expect(page.marks.has(RELOADED_KEY)).toBe(false);
    page.socket.close(4400, "reload");
    expect(page.reloads.count).toBe(1);
  });

  test("with no session storage the overlay shows and the page never reloads", () => {
    const page = fakePage(TOKEN, "ok", "", "blocked");
    const seen = frames(page.transport);
    page.socket.open();
    page.socket.close(4400, "reload");
    expect(page.reloads.count).toBe(0);
    expect(seen.at(-1)?.frame).toMatchObject({ kind: "engine", state: "out-of-date" });
  });

  test("a pair screen waits for the reload too, and shows out of date only after it", () => {
    const first = fakePage(null, "ok", "", "unmarked");
    frames(first.transport);
    first.refuseJoin();
    first.transport.pair("7K3MQR9X");
    first.socket.open();
    first.socket.close(4400, "reload");
    expect(first.reloads.count).toBe(1);
    expect(first.transport.pairingView()).not.toEqual({ kind: "out-of-date" });
  });
});

describe("close codes", () => {
  test("4400: the page is out of date, pending sends end, and nothing reconnects", async () => {
    const page = fakePage();
    const store = createStore(page.transport);
    page.socket.open();
    const pending = store.send(withdraw);

    page.socket.close(4400, "reload");

    await expect(pending).rejects.toBeInstanceOf(EngineUnavailableError);
    expect(store.getSnapshot().engine).toEqual({
      state: "out-of-date",
      message: PAGE_OUT_OF_DATE_TEXT,
      stderrTail: [],
    });
    page.wake();
    vi.advanceTimersByTime(600_000);
    expect(page.sockets).toHaveLength(1);
  });

  test("4401 ends the store's waiters: a send that failed before the revoke is not replayed once the tab pairs again", async () => {
    const page = fakePage();
    const store = createStore(page.transport);
    page.socket.open();
    page.socket.push(snapshot(2));
    const pending = store.send(withdraw);
    page.socket.close(1006);
    vi.advanceTimersByTime(RECONNECT_WAITS_MS[0]);
    page.socket.open();

    page.socket.close(4401);
    page.transport.pair("7K3MQR9X");
    page.socket.open();
    page.socket.push({ type: "paired", token: OTHER_TOKEN });
    page.socket.push(snapshot(1));

    await expect(pending).rejects.toBeInstanceOf(EngineUnavailableError);
    expect(page.sockets.flatMap((socket) => socket.requests)).toEqual([withdraw]);
    expect(store.getSnapshot().engine.state).toBe("ready");
  });

  test("4401: the token is forgotten and the pair screen shows, with no reconnect", () => {
    const page = fakePage();
    frames(page.transport);
    page.socket.open();

    page.socket.close(4401);

    expect(page.kept.has(TOKEN_KEY)).toBe(false);
    expect(page.transport.pairingView()).toEqual({ kind: "pairing", sending: false, problem: TOKEN_FORGOTTEN });
    page.wake();
    vi.advanceTimersByTime(600_000);
    expect(page.sockets).toHaveLength(1);
  });

  test("forget() signs out: the socket closes, the token goes, the store's waiters end, the code form shows with no problem, and nothing reconnects", async () => {
    const page = fakePage();
    const store = createStore(page.transport);
    page.socket.open();
    page.socket.push(snapshot(2));
    const pending = store.send(withdraw);
    const blob = page.transport.getAsset("a1");
    const pairing = vi.fn();
    page.transport.subscribePairing(pairing);

    page.transport.forget();

    expect(page.socket.closedByPage).toBe(true);
    expect(page.kept.has(TOKEN_KEY)).toBe(false);
    await expect(pending).rejects.toBeInstanceOf(EngineUnavailableError);
    await expect(blob).rejects.toThrow("engine_restarted");
    expect(page.transport.pairingView()).toEqual({ kind: "pairing", sending: false, problem: null });
    expect(pairing).toHaveBeenCalled();
    page.socket.close(1005);
    page.wake({ kind: "online" });
    vi.advanceTimersByTime(600_000);
    expect(page.sockets).toHaveLength(1);
  });

  test("forget() during a back-off clears its timer: no socket opens", () => {
    const page = fakePage();
    frames(page.transport);
    page.socket.open();
    page.socket.close(1006);

    page.transport.forget();

    page.wake({ kind: "online" });
    vi.advanceTimersByTime(600_000);
    expect(page.sockets).toHaveLength(1);
    expect(page.kept.has(TOKEN_KEY)).toBe(false);
    expect(page.transport.pairingView()).toEqual({ kind: "pairing", sending: false, problem: null });
  });

  test("after forget() a new code pairs again on one new socket", () => {
    const page = fakePage();
    frames(page.transport);
    page.socket.open();
    page.transport.forget();

    page.transport.pair("7K3MQR9X");
    page.socket.open();
    page.socket.push({ type: "paired", token: OTHER_TOKEN });

    expect(page.sockets).toHaveLength(2);
    expect(page.socket.messages[0]).toEqual({ pair: "7K3MQR9X", protocol: PROTOCOL_VERSION });
    expect(page.kept.get(TOKEN_KEY)).toBe(OTHER_TOKEN);
    expect(page.transport.pairingView()).toEqual({ kind: "linked" });
  });

  test("forget() on an out-of-date page forgets the token and stays out of date: only a reload helps", () => {
    const page = fakePage();
    const seen = frames(page.transport);
    page.socket.open();
    page.socket.close(4400, "reload");

    page.transport.forget();

    expect(page.kept.has(TOKEN_KEY)).toBe(false);
    expect(page.transport.pairingView()).toEqual({ kind: "out-of-date" });
    expect(seen.at(-1)?.frame).toMatchObject({ kind: "engine", state: "out-of-date" });
    page.transport.pair("7K3MQR9X");
    expect(page.sockets).toHaveLength(1);
  });

  test("4408 (no first message in time) is a lost connection: it reconnects", () => {
    const page = fakePage();
    frames(page.transport);
    page.socket.close(4408);
    vi.advanceTimersByTime(RECONNECT_WAITS_MS[0]);
    expect(page.sockets).toHaveLength(2);
  });
});

describe("pairing", () => {
  test("a_tab_with_no_token_tries_join_first", () => {
    const page = fakePage(null);
    expect(page.transport.pairingView()).toEqual({ kind: "joining" });
    // The pair screen alone starts it: the HUD (and its store) is not there yet.
    page.transport.subscribePairing(() => {});
    expect(page.sockets).toHaveLength(1);
    page.socket.open();
    expect(page.socket.messages).toEqual([{ join: true, protocol: PROTOCOL_VERSION }]);

    page.socket.push({ type: "paired", token: OTHER_TOKEN, name: "Safari on iPhone" });

    expect(page.kept.get(TOKEN_KEY)).toBe(OTHER_TOKEN);
    expect(page.transport.pairingView()).toEqual({ kind: "linked" });
    frames(page.transport);
    expect(page.sockets).toHaveLength(1);
  });

  test("a join is tried once per page: a wake, a back-off or a second subscribe sends no second one", () => {
    const page = fakePage(null);
    frames(page.transport);
    page.transport.subscribePairing(() => {});
    page.refuseJoin();
    page.wake({ kind: "online" });
    vi.advanceTimersByTime(600_000);
    expect(page.sockets).toHaveLength(1);
  });

  test("not_by_itself_shows_the_code_from_the_address", () => {
    const page = fakePage(null, "ok", "#pair=abcd2345");
    frames(page.transport);

    page.refuseJoin();

    expect(page.transport.pairingView()).toEqual({ kind: "scanned", sending: false, problem: null });
    // The code is never sent by itself: it works once, and the user presses Pair (board 7.5).
    vi.advanceTimersByTime(600_000);
    expect(page.sockets).toHaveLength(1);
    page.transport.pairScanned();
    expect(page.transport.pairingView()).toEqual({ kind: "scanned", sending: true, problem: null });
    page.socket.open();
    expect(page.socket.messages).toEqual([{ pair: "ABCD2345", protocol: PROTOCOL_VERSION }]);
  });

  test("the_fragment_is_removed_after_it_is_read", () => {
    const page = fakePage(TOKEN, "ok", "#pair=ABCD2345");
    frames(page.transport);
    page.transport.subscribePairing(() => {});
    page.wake({ kind: "online" });
    expect(page.fragmentReads.count).toBe(1);

    const replaced: string[] = [];
    const location = { hash: "#pair=ABCD2345", pathname: "/", search: "?x=1" };
    const history = {
      state: { kept: true },
      replaceState(state: unknown, _unused: string, url?: string | URL | null) {
        expect(state).toEqual({ kept: true });
        replaced.push(String(url));
        location.hash = "";
      },
    };
    expect(takeFragment(location, history)).toBe("#pair=ABCD2345");
    expect(replaced).toEqual(["/?x=1"]);
    expect(takeFragment(location, history)).toBe("");
    expect(replaced).toHaveLength(1);
  });

  test("with_no_fragment_the_code_field_shows", () => {
    const page = fakePage(null);
    frames(page.transport);
    page.refuseJoin();
    expect(page.transport.pairingView()).toEqual({ kind: "pairing", sending: false, problem: null });
  });

  test("an engine that knows no join (it closes 4401) shows the QR path, not 'no longer paired'", () => {
    const page = fakePage(null);
    const seen = frames(page.transport);
    page.socket.open();
    page.socket.close(4401, "token");
    expect(page.transport.pairingView()).toEqual({ kind: "pairing", sending: false, problem: null });
    expect(seen.at(-1)?.frame).not.toMatchObject({ state: "stopped" });
  });

  test("a join closed 4400 says the page is out of date", () => {
    const page = fakePage(null);
    frames(page.transport);
    page.socket.open();
    page.socket.close(4400, "reload");
    expect(page.transport.pairingView()).toEqual({ kind: "out-of-date" });
  });

  test("asked_shows_waiting_for_pair_with_the_name", () => {
    const page = fakePage(null, "ok", "#pair=ABCD2345");
    frames(page.transport);
    page.refuseJoin();
    page.transport.pairScanned();
    page.socket.open();

    page.socket.push({ type: "asked", ask: "k1", name: "Safari on iPhone" });

    expect(page.transport.pairingView()).toEqual({ kind: "asked", name: "Safari on iPhone" });
    page.socket.push({ type: "paired", token: OTHER_TOKEN, name: "Safari on iPhone" });
    expect(page.transport.pairingView()).toEqual({ kind: "linked" });
    expect(page.kept.get(TOKEN_KEY)).toBe(OTHER_TOKEN);
    expect(page.sockets).toHaveLength(2);
  });

  test("denied_and_expired_offer_try_again", () => {
    for (const reason of ["denied", "expired"]) {
      const page = fakePage(null, "ok", "#pair=ABCD2345");
      frames(page.transport);
      page.refuseJoin();
      page.transport.pairScanned();
      page.socket.open();
      page.socket.push({ type: "asked", ask: "k1", name: "Safari on iPhone" });

      page.socket.close(4403, reason);

      expect(page.transport.pairingView()).toEqual({ kind: "ended", problem: pairRefusalText(reason) });
      vi.advanceTimersByTime(600_000);
      expect(page.sockets).toHaveLength(2);
      // Try again: the code field, with no problem; the used code is not sent again.
      page.transport.tryAgain();
      expect(page.transport.pairingView()).toEqual({ kind: "pairing", sending: false, problem: null });
      page.transport.pairScanned();
      expect(page.sockets).toHaveLength(2);
    }
  });

  test("an ask whose socket drops with no answer ends: Try again", () => {
    const page = fakePage(null);
    frames(page.transport);
    page.refuseJoin();
    page.transport.pair("ABCD2345");
    page.socket.open();
    page.socket.push({ type: "asked", ask: "k1", name: "Safari on iPhone" });
    page.socket.close(1006);
    expect(page.transport.pairingView()).toEqual({ kind: "ended", problem: PAIRING_UNANSWERED });
  });

  test("a stored token that is not 64 hex characters is no token", () => {
    const page = fakePage("nope");
    frames(page.transport);
    expect(page.transport.pairingView()).toEqual({ kind: "joining" });
    expect(page.socket.handlers).toBeDefined();
    page.socket.open();
    expect(page.socket.messages).toEqual([{ join: true, protocol: PROTOCOL_VERSION }]);
  });

  test("text that is no code is refused here, with no socket", () => {
    const page = fakePage(null);
    frames(page.transport);
    page.refuseJoin();
    page.transport.pair("7K3M");
    expect(page.transport.pairingView()).toEqual({ kind: "pairing", sending: false, problem: NOT_A_CODE });
    expect(page.sockets).toHaveLength(1);
  });

  test("a code typed during the join waits: nothing is sent until the join is refused", () => {
    const page = fakePage(null);
    frames(page.transport);
    page.transport.pair("7K3MQR9X");
    expect(page.sockets).toHaveLength(1);
    expect(page.transport.pairingView()).toEqual({ kind: "joining" });
  });

  test("a code is sent as the first message; the answer's token is kept and the same socket goes on", () => {
    const page = fakePage(null);
    const seen = frames(page.transport);
    page.refuseJoin();
    const views: unknown[] = [];
    page.transport.subscribePairing(() => views.push(page.transport.pairingView()));

    page.transport.pair(" 7k3m-qr9x ");
    expect(page.transport.pairingView()).toEqual({ kind: "pairing", sending: true, problem: null });
    page.socket.open();
    expect(page.socket.messages).toEqual([{ pair: "7K3MQR9X", protocol: PROTOCOL_VERSION }]);

    page.socket.push({ type: "paired", token: OTHER_TOKEN });
    page.socket.push(snapshot(1));

    expect(page.kept.get(TOKEN_KEY)).toBe(OTHER_TOKEN);
    expect(views.at(-1)).toEqual({ kind: "linked" });
    expect(seen.at(-1)).toMatchObject({ frame: { type: "snapshot", rev: 1 } });
    expect(page.sockets).toHaveLength(2);
  });

  test("a send before the gateway's paired answer is refused, not sent on the pairing socket", async () => {
    const page = fakePage(null);
    frames(page.transport);
    page.refuseJoin();
    page.transport.pair("7K3MQR9X");
    page.socket.open();
    await expect(page.transport.send(withdraw)).resolves.toMatchObject({ ok: false, error: { code: "engine_restarted" } });
    expect(page.socket.messages).toHaveLength(1);
  });

  test("a second press while a code is on its way opens no second socket", () => {
    const page = fakePage(null);
    frames(page.transport);
    page.refuseJoin();
    page.transport.pair("7K3MQR9X");
    page.transport.pair("7K3MQR9X");
    expect(page.sockets).toHaveLength(2);
  });

  test("4403 shows the refusal in plain words; the code is not sent again until the user does", () => {
    const page = fakePage(null);
    frames(page.transport);
    page.refuseJoin();
    page.transport.pair("7K3MQR9X");
    page.socket.open();

    page.socket.close(4403, "spent");

    expect(page.transport.pairingView()).toEqual({
      kind: "pairing",
      sending: false,
      problem: "That code was used already. Make a new one in Settings, Remote HUD.",
    });
    page.wake();
    vi.advanceTimersByTime(600_000);
    expect(page.sockets).toHaveLength(2);

    page.transport.pair("ABCDEFGH");
    expect(page.sockets).toHaveLength(3);
  });

  test("4400 on a pairing says the page is out of date there, and no code is sent again", () => {
    const page = fakePage(null);
    frames(page.transport);
    page.refuseJoin();
    page.transport.pair("7K3MQR9X");
    page.socket.open();

    page.socket.close(4400, "reload");

    expect(page.transport.pairingView()).toEqual({ kind: "out-of-date" });
    page.transport.pair("ABCDEFGH");
    expect(page.transport.pairingView()).toEqual({ kind: "out-of-date" });
    expect(page.sockets).toHaveLength(2);
  });

  test("a paired answer whose token is not 64 hex closes that socket and asks the user to try again", () => {
    const page = fakePage(null);
    const seen = frames(page.transport);
    page.refuseJoin();
    page.transport.pair("7K3MQR9X");
    page.socket.open();

    page.socket.push({ type: "paired", token: "short" });

    expect(page.socket.closedByPage).toBe(true);
    expect(page.kept.has(TOKEN_KEY)).toBe(false);
    expect(page.transport.pairingView()).toEqual({ kind: "pairing", sending: false, problem: PAIRING_UNANSWERED });
    const count = seen.length;
    page.socket.close(1000);
    expect(seen).toHaveLength(count);
    page.transport.pair("7K3MQR9X");
    expect(page.sockets).toHaveLength(3);
  });

  test("a pairing whose socket drops with no answer asks the user to try again", () => {
    const page = fakePage(null);
    frames(page.transport);
    page.refuseJoin();
    page.transport.pair("7K3MQR9X");
    page.socket.close(1006);
    expect(page.transport.pairingView()).toEqual({ kind: "pairing", sending: false, problem: PAIRING_UNANSWERED });
    vi.advanceTimersByTime(600_000);
    expect(page.sockets).toHaveLength(2);
  });

  test("with storage blocked the token lives for the session: a reconnect sends it", () => {
    const page = fakePage(null, "blocked");
    frames(page.transport);
    page.refuseJoin();
    page.transport.pair("7K3MQR9X");
    page.socket.open();
    page.socket.push({ type: "paired", token: OTHER_TOKEN });
    page.socket.close(1006);

    vi.advanceTimersByTime(RECONNECT_WAITS_MS[0]);
    page.socket.open();
    expect(page.socket.messages).toEqual([{ token: OTHER_TOKEN, protocol: PROTOCOL_VERSION }]);
  });
});

describe("assets", () => {
  test("base64 round-trips every byte value, in a file larger than one chunk", () => {
    const bytes = new Uint8Array(300 * 1024).map((_, index) => (index * 7) % 256);
    const encoded = base64Of(bytes);
    expect(encoded).toBe(Buffer.from(bytes).toString("base64"));
    // Compared as bytes, not by toEqual: toEqual walks a typed array one element at a time
    // (about 1 s for these 300 KiB, past vitest's 5 s on a loaded machine), Buffer.compare at once.
    const decoded = bytesOf(encoded);
    expect(decoded).toBeInstanceOf(Uint8Array);
    expect(decoded.length).toBe(bytes.length);
    expect(Buffer.compare(decoded, bytes)).toBe(0);
  });

  test("putAsset sends an asset.put frame with the bytes in base64", async () => {
    const page = fakePage();
    frames(page.transport);
    page.socket.open();
    const bytes = new Uint8Array([0, 128, 255]);

    const reply = page.transport.putAsset({ id: "a1.png", name: "schéma.png", contentType: "image/png" }, bytes, "asset-put-a1.png");
    page.socket.push({ type: "reply", req: "asset-put-a1.png", ok: true, rev: 2 });

    await expect(reply).resolves.toMatchObject({ ok: true });
    expect(page.socket.requests).toEqual([
      {
        type: "asset.put",
        req: "asset-put-a1.png",
        asset: { id: "a1.png", name: "schéma.png", contentType: "image/png" },
        base64: "AID/",
      },
    ]);
  });

  test("a file over 20 MiB is refused too_large here, as the shell does", async () => {
    const page = fakePage();
    frames(page.transport);
    page.socket.open();
    const reply = page.transport.putAsset({ id: "a1", name: "big.bin", contentType: "application/octet-stream" }, new Uint8Array(20 * 1024 * 1024 + 1), "p1");
    await expect(reply).resolves.toMatchObject({ req: "p1", ok: false, rev: 0, error: { code: "too_large" } });
    expect(page.socket.requests).toEqual([]);
  });

  test("getAsset reads the bytes through an asset.get frame of its own id", async () => {
    const page = fakePage();
    frames(page.transport);
    page.socket.open();

    const blob = page.transport.getAsset("a1.png");
    const [request] = page.socket.requests;
    expect(request).toMatchObject({ type: "asset.get", id: "a1.png" });
    expect(request?.req).toMatch(/^asset-get-\d+$/);
    page.socket.push({ type: "reply", req: request?.req, ok: true, rev: 2, result: { contentType: "image/png", base64: "AID/" } });

    const read = await blob;
    expect(new Uint8Array(await read.arrayBuffer())).toEqual(new Uint8Array([0, 128, 255]));
    expect(read.type).toBe("image/png");
  });

  test(`at most ${ASSET_READS_AT_ONCE} asset.get requests go at once; the rest wait their turn`, async () => {
    const page = fakePage();
    frames(page.transport);
    page.socket.open();

    const blobs = Array.from({ length: 10 }, (_, index) => page.transport.getAsset(`a${index}`));
    expect(page.socket.requests).toHaveLength(ASSET_READS_AT_ONCE);
    const [first] = page.socket.requests;
    page.socket.push({ type: "reply", req: first?.req, ok: true, rev: 2, result: { contentType: "image/png", base64: "AID/" } });
    await blobs[0];

    await vi.waitFor(() => expect(page.socket.requests).toHaveLength(ASSET_READS_AT_ONCE + 1));
    expect(page.socket.requests.map((request) => (request.type === "asset.get" ? request.id : null))).toEqual(["a0", "a1", "a2", "a3"]);
  });

  test("an asset.get the connection lost is sent once more after the reconnect, under a new req", async () => {
    const page = fakePage();
    frames(page.transport);
    page.socket.open();
    const blob = page.transport.getAsset("a1.png");
    const [lost] = page.socket.requests;

    page.socket.close(1006);
    vi.advanceTimersByTime(RECONNECT_WAITS_MS[0]);
    const second = page.socket;
    second.open();
    expect(second.requests).toEqual([]);
    second.push(snapshot(1));
    await vi.waitFor(() => expect(second.requests).toHaveLength(1));
    const [again] = second.requests;
    expect(again).toMatchObject({ type: "asset.get", id: "a1.png" });
    expect(again?.req).not.toBe(lost?.req);
    second.push({ type: "reply", req: again?.req, ok: true, rev: 1, result: { contentType: "image/png", base64: "AID/" } });

    const read = await blob;
    expect(new Uint8Array(await read.arrayBuffer())).toEqual(new Uint8Array([0, 128, 255]));
  });

  test("an asset.get lost twice is unavailable", async () => {
    const page = fakePage();
    frames(page.transport);
    page.socket.open();
    const blob = page.transport.getAsset("a1.png");
    page.socket.close(1006);
    vi.advanceTimersByTime(RECONNECT_WAITS_MS[0]);
    page.socket.open();
    page.socket.push(snapshot(1));
    await vi.waitFor(() => expect(page.socket.requests).toHaveLength(1));

    page.socket.close(1006);

    await expect(blob).rejects.toThrow("engine_restarted");
  });

  test("4401 ends every asset.get, queued or waiting for a reconnect: none hangs", async () => {
    const page = fakePage();
    frames(page.transport);
    page.socket.open();
    const blobs = Array.from({ length: 5 }, (_, index) => page.transport.getAsset(`a${index}`));
    page.socket.close(1006);
    vi.advanceTimersByTime(RECONNECT_WAITS_MS[0]);
    page.socket.open();

    page.socket.close(4401);

    const settled = await Promise.allSettled(blobs);
    expect(settled.map((result) => result.status)).toEqual(["rejected", "rejected", "rejected", "rejected", "rejected"]);
  });

  test("a refused asset.get rejects with its code", async () => {
    const page = fakePage();
    frames(page.transport);
    page.socket.open();
    const blob = page.transport.getAsset("gone");
    const [request] = page.socket.requests;
    page.socket.push({ type: "reply", req: request?.req, ok: false, rev: 0, error: { code: "not_found", message: "no asset" } });
    await expect(blob).rejects.toThrow("not_found");
  });
});
