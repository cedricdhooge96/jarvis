import { expect, test } from "vitest";
import { inboxCommand } from "../model/inboxDocs";
import type { Reply } from "../protocol/generated/Reply";
import type { Request } from "../protocol/generated/Request";
import { sendDoc, type Send } from "./send";

/** A send that keeps each request and replies ok. */
function recording(): { send: Send; sent: Extract<Request, { type: "inbox.add" }>[] } {
  const sent: Extract<Request, { type: "inbox.add" }>[] = [];
  const send: Send = (request) => {
    if (request.type === "inbox.add") {
      sent.push(request);
    }
    return Promise.resolve({ req: request.req, ok: true, rev: 1 } as Reply);
  };
  return { send, sent };
}

const TICK = Date.parse("2026-10-30T10:00:00.000Z");

test("two docs written in one clock tick get strictly increasing at, and ids that sort the same way", async () => {
  const { send, sent } = recording();

  await sendDoc(send, inboxCommand("retry", "acme-demo-101", TICK), "Command", () => {});
  await sendDoc(send, inboxCommand("skip", "acme-demo-102", TICK), "Command", () => {});
  await sendDoc(send, inboxCommand("retry", "acme-demo-103", TICK - 5000), "Command", () => {});
  await sendDoc(send, inboxCommand("skip", "acme-demo-104", TICK + 60_000), "Command", () => {});

  expect(sent.map(({ doc }) => doc.at)).toEqual([
    "2026-10-30T10:00:00.000Z",
    "2026-10-30T10:00:00.001Z",
    "2026-10-30T10:00:00.002Z",
    "2026-10-30T10:01:00.000Z",
  ]);
  expect(sent.map(({ id, doc }) => id.startsWith(`${Date.parse(doc.at)}-command-`))).toEqual([true, true, true, true]);
  expect(sent.map(({ req }) => req)).toEqual(sent.map(({ id }) => `add-${id}`));
});

test("each HUD's writes are stamped on their own: another send starts from its own clock", async () => {
  const first = recording();
  const second = recording();

  await sendDoc(first.send, inboxCommand("retry", "acme-demo-101", TICK), "Command", () => {});
  await sendDoc(second.send, inboxCommand("retry", "acme-demo-101", TICK - 60_000), "Command", () => {});

  expect(second.sent.map(({ doc }) => doc.at)).toEqual(["2026-10-30T09:59:00.000Z"]);
});
