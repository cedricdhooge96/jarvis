import { inboxCommand, inboxId, inboxPlanCommand, stampedAfter } from "../model/inboxDocs";
import type { CommandType } from "../protocol/generated/CommandType";
import type { ErrorCode } from "../protocol/generated/ErrorCode";
import type { FlowId } from "../protocol/generated/FlowId";
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { ItemId } from "../protocol/generated/ItemId";
import type { Reply } from "../protocol/generated/Reply";
import type { Request } from "../protocol/generated/Request";

export type Send = (request: Request) => Promise<Reply>;

/** Why the engine refused a request: its message, else its code. */
export function replyError(reply: Reply): string {
  return reply.error?.message ?? reply.error?.code ?? "unknown error";
}

/** Why a send threw. */
export function errorText(error: unknown): string {
  return error instanceof Error ? error.message : "unknown error";
}

/** How a send went: through, or why not (the engine's refusal in `wording`'s words, `by` the engine; or why it threw, `by` the send). */
export type SendOutcome = { ok: true } | { ok: false; why: string; by: "engine" | "send" };

/** Sends `request`; resolves how it went, in `wording`'s words for a known refusal. Never rejects. */
export async function trySend(send: Send, request: Request, wording: Partial<Record<ErrorCode, string>> = {}): Promise<SendOutcome> {
  try {
    const reply = await send(request);
    if (reply.ok) {
      return { ok: true };
    }
    return { ok: false, why: (reply.error && wording[reply.error.code]) ?? replyError(reply), by: "engine" };
  } catch (error) {
    return { ok: false, why: errorText(error), by: "send" };
  }
}

/**
 * Sends `request` and puts the outcome in the banner: cleared on success, else "<what> not sent:"
 * and why, in `wording`'s words for a known refusal. Resolves whether it went through.
 */
export async function sendWithNotice(
  send: Send,
  request: Request,
  what: string,
  onNotice: (text: string | null) => void,
  wording: Partial<Record<ErrorCode, string>> = {},
): Promise<boolean> {
  const outcome = await trySend(send, request, wording);
  onNotice(outcome.ok ? null : `${what} not sent: ${outcome.why}`);
  return outcome.ok;
}

/**
 * The time of each HUD's last write, by its `send` (one per store): every inbox doc the HUD writes
 * goes through `writeDoc`, which stamps it strictly after the one before (`stampedAfter`).
 */
const lastWrites = new WeakMap<Send, number>();

/**
 * Writes `doc` to the inbox as `inbox.add` under a new id (`inboxId`), its `req` fresh from that id.
 * The doc is stamped after the HUD's previous write, so two docs of one clock tick keep the order
 * they were written in. Resolves how it went (`trySend`).
 */
export function writeDoc(send: Send, doc: InboxDoc): Promise<SendOutcome> {
  const stamped = stampedAfter(doc, lastWrites.get(send) ?? null);
  lastWrites.set(send, Date.parse(stamped.at));
  const id = inboxId(stamped);
  return trySend(send, { type: "inbox.add", req: `add-${id}`, id, doc: stamped });
}

/** `writeDoc` with the banner telling how it went (`sendWithNotice`'s words). Resolves whether it went through. */
export async function sendDoc(send: Send, doc: InboxDoc, what: string, onNotice: (text: string | null) => void): Promise<boolean> {
  const outcome = await writeDoc(send, doc);
  onNotice(outcome.ok ? null : `${what} not sent: ${outcome.why}`);
  return outcome.ok;
}

/** Writes a `plan` command for `item` at `now`: "Plan first" turned `on` or off. */
export function sendPlanCommand(send: Send, item: ItemId, on: boolean, now: number, onNotice: (text: string | null) => void) {
  return sendDoc(send, inboxPlanCommand(item, on, now), "Plan first", onNotice);
}

/** Writes a `changeFlow` command (board 5.14's Change flow): `item` runs `flow`, before its start. */
export function sendChangeFlow(send: Send, item: ItemId, flow: FlowId, now: number, onNotice: (text: string | null) => void) {
  return sendDoc(send, { ...inboxCommand("changeFlow", item, now), flow }, "Change flow", onNotice);
}

/** Writes a command doc (stop, retry, skip) for `item` at `now`. */
export function sendCommand(send: Send, type: CommandType, item: ItemId | null, now: number, onNotice: (text: string | null) => void) {
  return sendDoc(send, inboxCommand(type, item, now), "Command", onNotice);
}
