import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import type { Channel, InvokeOptions } from "@tauri-apps/api/core";
import type { RelayFrame } from "../protocol/generated/RelayFrame";
import type { Request } from "../protocol/generated/Request";
import { PROTOCOL_VERSION } from "../protocol/version";
import { tauriShell } from "./shell";
import { TauriTransport } from "./tauri";

type Call = { cmd: string; args: unknown; options: InvokeOptions | undefined };
type Internals = { invoke: (cmd: string, args: unknown, options?: InvokeOptions) => Promise<unknown> };

/**
 * The shell, faked through `@tauri-apps/api/mocks`: commands go to `handle`, and `relay`
 * pushes a frame down the subscribed channel the way the Rust side does, with its index.
 */
class FakeShell {
  readonly calls: Call[] = [];
  channel: Channel<RelayFrame> | null = null;
  #index = 0;

  constructor(readonly handle: (cmd: string, args: Record<string, unknown>) => unknown) {
    mockIPC((cmd, args) => {
      const payload = (args ?? {}) as Record<string, unknown>;
      if (cmd === "engine_subscribe") {
        this.channel = payload.channel as Channel<RelayFrame>;
        this.#index = 0;
        return null;
      }
      return this.handle(cmd, payload);
    });
    // mockIPC drops invoke's options; keep them, since asset_put's headers carry its metadata.
    const internals = (window as unknown as { __TAURI_INTERNALS__: Internals }).__TAURI_INTERNALS__;
    const mocked = internals.invoke;
    internals.invoke = (cmd, args, options) => {
      this.calls.push({ cmd, args, options });
      return mocked(cmd, args, options);
    };
  }

  relay(frame: RelayFrame): void {
    if (!this.channel) {
      throw new Error("no channel subscribed");
    }
    const runCallback = (window as unknown as { __TAURI_INTERNALS__: { runCallback: (id: number, data: unknown) => void } })
      .__TAURI_INTERNALS__.runCallback;
    runCallback(this.channel.id, { index: this.#index, message: frame });
    this.#index += 1;
  }
}

const hello: Request = { type: "hello", req: "h1", protocol: PROTOCOL_VERSION };

beforeEach(() => {
  vi.stubGlobal("window", globalThis);
});

afterEach(() => {
  clearMocks();
  vi.unstubAllGlobals();
});

describe("TauriTransport", () => {
  test("subscribe opens one channel through engine_subscribe and fans its frames out", async () => {
    const shell = new FakeShell(() => null);
    const transport = new TauriTransport();
    const first: RelayFrame[] = [];
    const second: RelayFrame[] = [];
    const unsubscribe = transport.subscribe((frame) => first.push(frame));
    transport.subscribe((frame) => second.push(frame));
    await vi.waitFor(() => expect(shell.channel).not.toBeNull());

    const status: RelayFrame = { generation: 1, frame: { kind: "engine", state: "ready", message: null, stderrTail: [] } };
    shell.relay(status);
    unsubscribe();
    shell.relay(status);

    expect(shell.calls.filter((call) => call.cmd === "engine_subscribe")).toHaveLength(1);
    expect(first).toEqual([status]);
    expect(second).toEqual([status, status]);
  });

  test("send invokes engine_send and resolves with the reply from the channel", async () => {
    const shell = new FakeShell((cmd, args) => {
      if (cmd === "engine_send") {
        const request = args.request as Request;
        queueMicrotask(() => shell.relay({ generation: 1, frame: { kind: "event", type: "reply", req: request.req, ok: true, rev: 4 } }));
      }
      return null;
    });
    const transport = new TauriTransport();

    await expect(transport.send(hello)).resolves.toEqual({ req: "h1", ok: true, rev: 4 });
    expect(shell.calls.find((call) => call.cmd === "engine_send")?.args).toEqual({ request: hello });
  });

  test("an engine_send refused with an error code resolves as that error's reply", async () => {
    new FakeShell(() => Promise.reject("engine_restarted"));
    const transport = new TauriTransport();
    await expect(transport.send(hello)).resolves.toMatchObject({
      req: "h1",
      ok: false,
      rev: 0,
      error: { code: "engine_restarted" },
    });
  });

  test("an engine_send failing with anything else rejects", async () => {
    new FakeShell(() => Promise.reject("no window"));
    const transport = new TauriTransport();
    await expect(transport.send(hello)).rejects.toThrow("no window");
  });

  test("putAsset sends the raw bytes with the metadata in headers, the name percent-encoded", async () => {
    const shell = new FakeShell((cmd) => {
      if (cmd === "asset_put") {
        queueMicrotask(() => shell.relay({ generation: 1, frame: { kind: "event", type: "reply", req: "p1", ok: true, rev: 2 } }));
      }
      return null;
    });
    const transport = new TauriTransport();
    const bytes = new Uint8Array([1, 2, 3]);

    const reply = await transport.putAsset({ id: "a1.png", name: "schéma 🚀.png", contentType: "image/png" }, bytes, "p1");

    expect(reply).toEqual({ req: "p1", ok: true, rev: 2 });
    const call = shell.calls.find((entry) => entry.cmd === "asset_put");
    expect(call?.args).toBe(bytes);
    expect(call?.options?.headers).toEqual({
      "x-req": "p1",
      "x-asset-id": "a1.png",
      "x-asset-name": "sch%C3%A9ma%20%F0%9F%9A%80.png",
      "x-asset-type": "image/png",
    });
  });

  test("putAsset refused before the engine (too_large) resolves as that error's reply", async () => {
    new FakeShell(() => Promise.reject("too_large"));
    const transport = new TauriTransport();
    await expect(
      transport.putAsset({ id: "a1", name: "big.bin", contentType: "application/octet-stream" }, new Uint8Array(1), "p1"),
    ).resolves.toMatchObject({ req: "p1", ok: false, error: { code: "too_large" } });
  });

  test("getAsset turns asset_get's bytes into a blob", async () => {
    const shell = new FakeShell((cmd) => (cmd === "asset_get" ? new Uint8Array([9, 8]).buffer : null));
    const transport = new TauriTransport();
    const blob = await transport.getAsset("a1");
    expect(new Uint8Array(await blob.arrayBuffer())).toEqual(new Uint8Array([9, 8]));
    expect(shell.calls.find((call) => call.cmd === "asset_get")?.args).toEqual({ id: "a1" });
  });
});

describe("tauriShell", () => {
  test("about reads the data folder and the log file through app_about (spec S7)", async () => {
    const about = { dataDir: "/home/reviewer-a/.local/share/dev.jarvis.hud", logPath: "/home/reviewer-a/.local/share/dev.jarvis.hud/logs/Jarvis.log" };
    const shell = new FakeShell((cmd) => (cmd === "app_about" ? about : null));

    await expect(tauriShell.about()).resolves.toEqual(about);
    expect(shell.calls.map((call) => call.cmd)).toEqual(["app_about"]);
  });
});
