import { Channel, invoke } from "@tauri-apps/api/core";
import type { AssetMeta } from "../protocol/generated/AssetMeta";
import type { ErrorCode } from "../protocol/generated/ErrorCode";
import type { RelayFrame } from "../protocol/generated/RelayFrame";
import type { Reply } from "../protocol/generated/Reply";
import type { Request } from "../protocol/generated/Request";
import { replyOf, type Transport } from "./transport";

const ERROR_CODES: ReadonlySet<string> = new Set<ErrorCode>([
  "invalid",
  "exists",
  "taken",
  "not_found",
  "too_large",
  "protocol",
  "io",
  "engine_restarted",
]);

/**
 * The transport inside the Tauri window. One `Channel`, opened with `engine_subscribe`,
 * carries every relayed frame in order; a reply frame also settles the `send` that waits
 * on its `req`.
 *
 * A command the shell refuses with an error code (`engine_restarted` while the engine is
 * down, `too_large` for an asset over 20 MiB) never reaches the engine; it resolves as a
 * reply with that code and `rev` 0, which no watermark waits on. Any other invoke failure
 * rejects.
 */
export class TauriTransport implements Transport {
  readonly #listeners = new Set<(frame: RelayFrame) => void>();
  readonly #pending = new Map<string, (reply: Reply) => void>();
  #channel: Channel<RelayFrame> | null = null;

  subscribe(onFrame: (frame: RelayFrame) => void): () => void {
    this.#listeners.add(onFrame);
    this.#open();
    return () => {
      this.#listeners.delete(onFrame);
    };
  }

  send(request: Request): Promise<Reply> {
    return this.#awaitReply(request.req, () => invoke("engine_send", { request }));
  }

  /**
   * The raw bytes as the body; the metadata in headers, the name percent-encoded (headers are
   * Latin-1). The type goes in `x-asset-type`: Tauri's IPC sets `Content-Type` itself
   * (`application/octet-stream` for a raw body), over any value passed here.
   */
  putAsset(meta: AssetMeta, bytes: Uint8Array, req: string): Promise<Reply> {
    return this.#awaitReply(req, () =>
      invoke("asset_put", bytes, {
        headers: {
          "x-req": req,
          "x-asset-id": meta.id,
          "x-asset-name": encodeURIComponent(meta.name),
          "x-asset-type": meta.contentType,
        },
      }),
    );
  }

  /** The shell answers with the bare bytes (`tauri::ipc::Response`), so the blob has no type. */
  async getAsset(id: string): Promise<Blob> {
    const bytes = await invoke<ArrayBuffer>("asset_get", { id });
    return new Blob([bytes]);
  }

  #open(): void {
    if (this.#channel) {
      return;
    }
    const channel = new Channel<RelayFrame>((frame) => this.#deliver(frame));
    this.#channel = channel;
    invoke("engine_subscribe", { channel }).catch((error: unknown) => {
      // A failed subscribe leaves no channel, so the next subscribe or send tries again.
      if (this.#channel === channel) {
        this.#channel = null;
      }
      console.error("engine_subscribe failed", error);
    });
  }

  #deliver(frame: RelayFrame): void {
    const payload = frame.frame;
    for (const listener of this.#listeners) {
      listener(frame);
    }
    if (payload.kind === "event" && payload.type === "reply" && payload.req !== null) {
      const resolve = this.#pending.get(payload.req);
      if (resolve) {
        this.#pending.delete(payload.req);
        resolve(replyOf(payload));
      }
    }
  }

  async #awaitReply(req: string, command: () => Promise<unknown>): Promise<Reply> {
    this.#open();
    const reply = new Promise<Reply>((resolve) => this.#pending.set(req, resolve));
    try {
      await command();
    } catch (error) {
      this.#pending.delete(req);
      const message = String(error);
      if (ERROR_CODES.has(message)) {
        return { req, ok: false, rev: 0, error: { code: message as ErrorCode, message } };
      }
      throw new Error(message, { cause: error });
    }
    return reply;
  }
}
