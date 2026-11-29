/* Messages to an Item's agent, its history lines and its type. */
import type { HistoryMark } from "./historyWords";
import type { Item } from "../protocol/generated/Item";
import type { ItemId } from "../protocol/generated/ItemId";
import type { ItemNumber } from "../protocol/generated/ItemNumber";
import type { Timestamp } from "../protocol/generated/Timestamp";
import type { Tone, StoredMessage, HistoryEntry } from "./types";
import { historyTime } from "./time";

const HISTORY_SHOWN = 8;

/** The name of an item's agent: `gh-<n>`, or `gh-<repo name>-req-<k>` for a request-born item. */
export function agentNameOf(item: { n?: ItemNumber; repo?: string }): string {
  const n = String(item.n ?? "");
  return /^\d+$/.test(n) ? `gh-${n}` : `gh-${String(item.repo ?? "").split("/").at(-1)}-${n}`;
}

const UNMESSAGEABLE_CLASSES = new Set<string>(["todo", "chained", "done", "skipped"]);

/**
 * Whether the user can message the item's agent: its agent lives (working or blocked: the engine hands it the message
 * whatever the Item's class, board 5.14), or it has a worker or a PR branch and is neither waiting nor finished; never a
 * skipped Item (the engine's `ITEM_SKIPPED`).
 */
export function canMessage(item: Pick<Item, "worker" | "pr" | "class">): boolean {
  if (item.class === "skipped") {
    return false;
  }
  const lives = item.worker?.state === "working" || item.worker?.state === "blocked";
  return lives || (Boolean(item.worker || item.pr) && !UNMESSAGEABLE_CLASSES.has(item.class));
}

const DELIVERIES: readonly (readonly [RegExp, string, Tone])[] = [
  [/^sent\b/i, "sent", "success"],
  [/^resumed\b/i, "resumed", "progress"],
  [/^new agent\b/i, "new agent", "progress"],
];

/** Where a message stands: `word` for the history head, `chip` for its history line, and a tone. */
export type MessageState = { word: string; chip: string; tone: Tone };

/**
 * Where a message to `agent` stands, from the note Jarvis wrote on its doc. Sending until Jarvis took it; taken
 * with no note, sent; a note that names no delivery is the reason it failed.
 */
export function messageState(message: Pick<StoredMessage, "doneAt" | "note">, agent: string): MessageState {
  if (!message.doneAt) {
    return { word: "sending", chip: "sending", tone: "idle" };
  }
  const note = String(message.note ?? "").trim();
  if (!note) {
    return { word: "sent", chip: "sent", tone: "success" };
  }
  const delivery = DELIVERIES.find(([pattern]) => pattern.test(note));
  if (!delivery) {
    return { word: "not sent", chip: note, tone: "danger" };
  }
  const [, word, tone] = delivery;
  return { word, chip: word === "resumed" ? `resumed ${agent}` : word, tone };
}

/** A history line for the page, with the message it stands for when the user wrote it. */
export type HistoryLine = {
  time: string;
  line: string;
  message?: { agent: string; state: MessageState };
  /** The line's mark, once it reads in the board's words (`historyWords`): it went through, it failed, or none. */
  mark?: HistoryMark;
};

/**
 * The last eight history lines of an item, oldest first, as "hh:mm" and the line. The user's `messages` to the
 * item's agent join them by time, each with `message: {agent, state}`.
 */
export function historyLines(
  item: { id?: ItemId; n?: ItemNumber; repo?: string; history?: unknown },
  messages: readonly StoredMessage[] = [],
  now: number = Date.now(),
): HistoryLine[] {
  const agent = agentNameOf(item);
  const sent = messages
    .filter((message) => message.item === item.id)
    .map((message) => ({
      at: message.at,
      line: `“${message.text}”`,
      message: { agent, state: messageState(message, agent) },
    }));
  const lines = Array.isArray(item.history)
    ? (item.history as HistoryEntry[]).map(({ at, line }): { at: Timestamp; line: string } => ({ at, line }))
    : [];
  return [...lines, ...sent]
    .toSorted((left, right) => (Date.parse(left.at) || 0) - (Date.parse(right.at) || 0))
    .slice(-HISTORY_SHOWN)
    .map(({ at, ...entry }) => ({ time: historyTime(at, now), ...entry }));
}

/** The agent and state of the user's latest message to the item's agent, or null; `messages` are oldest first. */
export function latestMessage(
  item: { id?: ItemId; n?: ItemNumber; repo?: string },
  messages: readonly StoredMessage[],
): { agent: string; state: MessageState } | null {
  const latest = messages.findLast((message) => message.item === item.id);
  const agent = agentNameOf(item);
  return latest ? { agent, state: messageState(latest, agent) } : null;
}

/** The item type as a screen reader reads it (the Item panel's name): "Feature", or "Issue" without one. */
export function itemTypeName(item: { type?: unknown }): string {
  const type = typeof item.type === "string" ? item.type.trim() : "";
  return type || "Issue";
}

/** The item type the rater wrote, in upper case, or "ISSUE" without one. */
export function itemTypeLabel(item: { type?: unknown }): string {
  const type = typeof item.type === "string" ? item.type.trim() : "";
  return type ? type.toUpperCase() : "ISSUE";
}
