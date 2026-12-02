import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import inboxMessageJson from "../../../fixtures/samples/inbox-message.json";
import type { EngineStatus } from "../protocol/generated/EngineStatus";
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Item } from "../protocol/generated/Item";
import { MESSAGE_OPEN_KEY } from "./App";
import { FIXED_NOW, mountApp, OTHER_ITEM, pasteFiles, SAMPLES, seedWith, unmountAll, type Mounted } from "./test-support";

afterEach(unmountAll);

const item = SAMPLES.item;
const SEED = seedWith();
const READY: EngineStatus = { state: "ready", message: null, stderrTail: [] };
const STOPPED: EngineStatus = { state: "stopped", message: "the engine stopped", stderrTail: [] };

const panel = () => screen.findByRole("region", { name: "Feature" });
const toggleOf = () => document.getElementById("message-toggle");
const composerOf = () => document.getElementById("message-composer");
const fieldOf = () => document.getElementById("message-text") as HTMLInputElement;

/** The inbox docs the HUD wrote. */
function written(app: Mounted): InboxDoc[] {
  return app.transport.sent.flatMap((request) => (request.type === "inbox.add" ? [request.doc] : []));
}

const messageDoc = (id: string, fields: Partial<InboxEntry> = {}) => ({ id, ...inboxMessageJson, ...fields }) as InboxEntry;
const sent = (id: string, at: string, note: string) => messageDoc(id, { at, doneAt: at, note } as Partial<InboxEntry>);

/** Opens the composer with its toggle; the field has the focus. */
async function openComposer() {
  await userEvent.click(toggleOf()!);
  await waitFor(() => expect(document.activeElement).toBe(fieldOf()));
}

describe("message the item's agent", () => {
  // Board 5.14 (P3 Task 17, Ruling R29): "Message the agent" is the first of the Item panel's commands, in the plain look;
  // the history head holds no toggle any more.
  test("puts the toggle first in the Item panel's commands, and none in the history head", async () => {
    mountApp({ fixture: SEED });
    const shown = await panel();
    const toggle = toggleOf()!;

    expect(toggle.parentElement!.dataset["part"]).toBe("item-commands");
    expect(toggle.parentElement!.firstElementChild).toBe(toggle);
    expect(toggle.textContent).toBe("Message the agent");
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    expect(toggle.getAttribute("aria-controls")).toBe("message-composer");
    expect([toggle.dataset["action"], toggle.dataset["agent"]]).toEqual(["toggle-message", "gh-101"]);
    // The plain look: outlined in cyan.
    expect(getComputedStyle(toggle).borderTopColor).toBe("rgb(79, 216, 255)");
    const head = shown.querySelector("[data-action=toggle-history]")!.parentElement!;
    expect(head.querySelector("[data-action=toggle-message]")).toBeNull();
    expect(head.firstElementChild!.textContent).toMatch(/^History · last \d\d:\d\d$/);
    expect(shown.textContent).not.toMatch(/TLDR/);
  });

  test("shows no toggle for an item without a worker or a PR, a waiting or finished item, or a read-only page", async () => {
    const cases: Item[] = [
      { ...item, worker: null, pr: null },
      // Waiting or finished, its agent ended: a live agent takes a message whatever the class (P3 Task 17, board 5.14).
      ...(["todo", "chained", "done"] as const).map((itemClass) => ({ ...item, class: itemClass, worker: { ...item.worker!, state: "done" as const } })),
      // A skipped Item never: the engine refuses it (`ITEM_SKIPPED`), even with its agent still listed working.
      { ...item, class: "skipped" },
    ];
    for (const entry of cases) {
      mountApp({ fixture: seedWith({ items: { "acme-demo-101": entry } }) });
      await panel();
      expect([toggleOf(), composerOf()], entry.class).toEqual([null, null]);
      unmountAll();
    }
    mountApp({ fixture: SEED, status: STOPPED });
    await panel();
    expect([toggleOf(), composerOf()]).toEqual([null, null]);
  });

  test("costs no height while idle: the hidden composer under the commands takes no room", async () => {
    mountApp({ fixture: SEED });
    await panel();
    const composer = composerOf()!;
    expect(composer.hidden).toBe(true);
    expect(composer.checkVisibility()).toBe(false);
    expect(composer.getBoundingClientRect().height).toBe(0);
  });

  test("an Item with no history yet has the toggle in its commands, the composer under them, and no history box", async () => {
    mountApp({ fixture: seedWith({ items: { "acme-demo-101": { ...item, history: {} } } }) });
    const shown = await panel();

    expect(toggleOf()!.parentElement!.nextElementSibling).toBe(composerOf());
    expect(shown.querySelector("[data-action=toggle-history]")).toBeNull();
    expect(shown.querySelector("ol")).toBeNull();
  });

  test("a click opens the composer and focuses its field; a second click closes it; the state is remembered", async () => {
    mountApp({ fixture: SEED });
    await panel();

    await openComposer();
    const toggle = toggleOf()!;
    const composer = composerOf()!;
    expect(toggle.getAttribute("aria-expanded")).toBe("true");
    expect(composer.hidden).toBe(false);
    // The composer opens under the commands.
    expect(composer.previousElementSibling).toBe(toggle.parentElement);
    const form = composer.querySelector("form")!;
    expect([form.dataset["action"], form.dataset["item"]]).toEqual(["send-message", "acme-demo-101"]);
    const field = screen.getByRole("textbox", { name: "Message gh-101" }) as HTMLInputElement;
    expect(field).toBe(fieldOf());
    expect([field.localName, field.name, field.autocomplete, field.value, field.placeholder]).toEqual([
      "input",
      "answer",
      "off",
      "",
      "What should gh-101 know?",
    ]);
    expect(within(form).getByRole("button", { name: "Send" }).getAttribute("type")).toBe("submit");
    expect(window.localStorage.getItem(MESSAGE_OPEN_KEY)).toBe("true");

    await userEvent.click(toggle);

    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    expect(composer.hidden).toBe(true);
    expect(window.localStorage.getItem(MESSAGE_OPEN_KEY)).toBe("false");
  });

  test("opens with the composer open when the viewer left it open", async () => {
    window.localStorage.setItem(MESSAGE_OPEN_KEY, "true");
    mountApp({ fixture: SEED });
    await panel();

    expect(toggleOf()!.getAttribute("aria-expanded")).toBe("true");
    expect(composerOf()!.hidden).toBe(false);
  });

  test("Esc in the composer closes it and gives the focus back to the toggle; Esc elsewhere leaves it open", async () => {
    mountApp({ fixture: SEED });
    const shown = await panel();
    await openComposer();

    within(shown).getByRole("button", { name: "Show history" }).focus();
    await userEvent.keyboard("{Escape}");
    const afterOutside = toggleOf()!.getAttribute("aria-expanded");
    fieldOf().focus();
    await userEvent.keyboard("{Escape}");

    expect(afterOutside).toBe("true");
    expect(toggleOf()!.getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(toggleOf());
  });

  test("Send writes a message doc for the item, wakes Jarvis and closes the composer", async () => {
    const app = mountApp({ fixture: SEED });
    await panel();
    await openComposer();

    await userEvent.type(fieldOf(), "  I see a problem in the PR  ");
    await userEvent.click(within(composerOf()!).getByRole("button", { name: "Send" }));

    await waitFor(() => expect(toggleOf()!.getAttribute("aria-expanded")).toBe("false"));
    const request = app.transport.sent.find((sent) => sent.type === "inbox.add")!;
    expect(request.type === "inbox.add" && request.doc).toEqual({
      kind: "message",
      item: "acme-demo-101",
      text: "I see a problem in the PR",
      attachments: [],
      at: new Date(FIXED_NOW).toISOString(),
      doneAt: null,
      note: null,
    });
    expect(request.type === "inbox.add" && request.id).toMatch(new RegExp(`^${FIXED_NOW}-message-`));
    expect(window.localStorage.getItem(MESSAGE_OPEN_KEY)).toBe("false");
    expect(document.activeElement).toBe(toggleOf());
    expect(app.playerFake.said).toContainEqual([{ key: "answer-sent", text: "Noted, sir." }]);
    // The draft went with the message.
    await userEvent.click(toggleOf()!);
    expect(fieldOf().value).toBe("");
  });

  test("an empty message writes nothing", async () => {
    const app = mountApp({ fixture: SEED });
    await panel();
    await openComposer();

    await userEvent.type(fieldOf(), "   ");
    await userEvent.keyboard("{Enter}");

    expect(written(app)).toEqual([]);
    expect(toggleOf()!.getAttribute("aria-expanded")).toBe("true");
  });

  test("uploads the chosen files and sends their asset records with the message", async () => {
    const app = mountApp({ fixture: SEED });
    await panel();
    await openComposer();
    const box = composerOf()!.querySelector<HTMLElement>("[data-attach-scope]")!;

    expect(box.dataset["attachScope"]).toBe("message:acme-demo-101");
    expect(box.contains(fieldOf())).toBe(true);
    pasteFiles(box, [new File(["png-bytes"], "shot.png", { type: "image/png" })]);
    const clip = within(composerOf()!).getByRole("button", { name: "Attach files, 1 chosen" });
    expect([clip.id, clip.dataset["scope"], box.contains(clip)]).toEqual(["attach-message", "message:acme-demo-101", true]);
    await userEvent.type(fieldOf(), "See the screenshot");
    await userEvent.click(within(composerOf()!).getByRole("button", { name: "Send" }));

    await waitFor(() => expect(written(app)).toHaveLength(1));
    const [doc] = written(app);
    expect(doc?.kind === "message" && doc.attachments.map(({ name, contentType }) => [name, contentType])).toEqual([["shot.png", "image/png"]]);
    await waitFor(() => expect(screen.queryByRole("list", { name: "Files to send" })).toBeNull());
  });

  test("Send with files and no text asks for a message and writes nothing", async () => {
    const app = mountApp({ fixture: SEED });
    await panel();
    await openComposer();
    pasteFiles(composerOf()!.querySelector("[data-attach-scope]")!, [new File(["png-bytes"], "shot.png", { type: "image/png" })]);

    await userEvent.click(within(composerOf()!).getByRole("button", { name: "Send" }));

    expect(within(composerOf()!).getByRole("alert").textContent).toBe("Type a message to send the attachments");
    expect(written(app)).toEqual([]);
  });

  test("shows each message as a history line with its state chip, from the note Jarvis wrote", async () => {
    const inbox = [
      messageDoc("1-message-a", { at: "2026-10-28T09:41:00Z", text: "Keep the animation" } as Partial<InboxEntry>),
      sent("2-message-b", "2026-10-28T09:42:00Z", "sent to gh-101"),
      sent("3-message-c", "2026-10-28T09:43:00Z", "resumed gh-101"),
      sent("4-message-d", "2026-10-28T09:44:00Z", "new agent gh-101 on fix/101-export"),
      sent("5-message-e", "2026-10-28T09:45:00Z", "the item was skipped"),
    ];
    mountApp({ fixture: seedWith({ inbox }) });
    const shown = await panel();
    await userEvent.click(within(shown).getByRole("button", { name: "Show history" }));

    const TONES: Record<string, string> = {
      "rgb(143, 166, 186)": "muted",
      "rgb(91, 227, 154)": "green",
      "rgb(79, 216, 255)": "cyan",
      "rgb(255, 90, 102)": "red",
    };
    const lines = [...shown.querySelectorAll("li[data-kind=message]")];
    const chips = lines.map((line) => {
      const chip = line.querySelector<HTMLElement>("[data-part=after]")!.firstElementChild as HTMLElement;
      return [TONES[getComputedStyle(chip).color], chip.textContent];
    });
    expect(chips).toEqual([
      ["muted", "sending"],
      ["green", "sent"],
      ["cyan", "resumed gh-101"],
      ["cyan", "new agent"],
      ["red", "the item was skipped"],
    ]);
    expect(lines[0]!.textContent).toMatch(/^\d\d:\d\d {2}You → gh-101: “Keep the animation” sending$/);
  });

  // Issue #86: no message shows "sending" past the time limit; Retry withdraws it and writes the same words again.
  test("a message Jarvis did not take in 60 s reads not delivered, and Retry sends it again", async () => {
    const at = new Date(FIXED_NOW).toISOString();
    const app = mountApp({ fixture: seedWith({ inbox: [messageDoc("1-message-a", { at, text: "Restart the QA server" } as Partial<InboxEntry>)] }) });
    const shown = await panel();
    await userEvent.click(within(shown).getByRole("button", { name: "Show history" }));
    const chip = () => shown.querySelector<HTMLElement>("li[data-kind=message] [data-part=after]")!.textContent;
    expect(chip()).toBe("sending");
    expect(shown.querySelector("[data-action=retry-message]")).toBeNull();

    act(() => app.clock.advance(60_000));

    await waitFor(() => expect(chip()).toBe("not delivered in 60 sRetry"));
    await userEvent.click(shown.querySelector<HTMLElement>("[data-action=retry-message]")!);
    await waitFor(() => expect(written(app).length).toBe(1));
    const withdrawn = app.transport.sent.flatMap((request) => (request.type === "inbox.withdraw" ? [request.id] : []));
    expect(withdrawn).toEqual(["1-message-a"]);
    expect(written(app).map((doc) => (doc.kind === "message" ? [doc.item, doc.text] : null))).toEqual([["acme-demo-101", "Restart the QA server"]]);
  });

  test("the collapsed history head shows the latest message's state; the open one says History", async () => {
    const inbox = [sent("1-message-a", "2026-10-28T09:41:00Z", "resumed gh-101"), sent("2-message-b", "2026-10-28T09:42:00Z", "sent to gh-101")];
    mountApp({ fixture: seedWith({ inbox }) });
    const shown = await panel();
    const label = shown.querySelector("[data-action=toggle-history]")!.parentElement!.firstElementChild!;
    const collapsed = label.textContent;
    const wideOnly = label.lastElementChild!.textContent;

    await userEvent.click(within(shown).getByRole("button", { name: "Show history" }));

    expect(collapsed).toBe("History · sent · you → gh-101");
    expect(wideOnly).toBe(" · you → gh-101");
    expect(label.textContent).toBe("History");
  });

  test("escapes the message text", async () => {
    mountApp({ fixture: seedWith({ inbox: [messageDoc("1-message-a", { text: "<b>bold</b>" } as Partial<InboxEntry>)] }) });
    const shown = await panel();

    expect(shown.textContent).toContain("“<b>bold</b>”");
    expect(shown.querySelector("b")).toBeNull();
  });

  test("a message draft survives an engine restart", async () => {
    const app = mountApp({ fixture: SEED });
    await panel();
    await openComposer();
    await userEvent.type(fieldOf(), "Keep the old label");
    pasteFiles(composerOf()!.querySelector("[data-attach-scope]")!, [new File(["png-bytes"], "shot.png", { type: "image/png" })]);

    // The engine goes: the HUD cannot write, so the composer leaves the panel; a new engine comes back.
    act(() => app.transport.emitStatus(STOPPED));
    await waitFor(() => expect(composerOf()).toBeNull());
    act(() => app.transport.restart());
    act(() => app.transport.emitStatus(READY));
    await waitFor(() => expect(composerOf()).not.toBeNull());

    expect(toggleOf()!.getAttribute("aria-expanded")).toBe("true");
    expect(fieldOf().value).toBe("Keep the old label");
    expect(within(composerOf()!).getByRole("button", { name: "Attach files, 1 chosen" })).toBeTruthy();
  });

  test("a message draft and its files survive closing the composer and selecting another item", async () => {
    mountApp({ fixture: seedWith({ items: { "acme-demo-102": { ...OTHER_ITEM, class: "in-review", worker: SAMPLES.item.worker } } }) });
    await panel();
    await openComposer();
    await userEvent.type(fieldOf(), "Keep the old label");
    pasteFiles(composerOf()!.querySelector("[data-attach-scope]")!, [new File(["png-bytes"], "shot.png", { type: "image/png" })]);

    await userEvent.keyboard("{Escape}");
    await userEvent.click(screen.getByTestId("hex-acme-demo-102"));
    await waitFor(() => expect(composerOf()!.querySelector("form")!.dataset["item"]).toBe("acme-demo-102"));
    // Another Item's agent has its own draft and files; the open state is the viewer's, across Items.
    await openComposer();
    expect(fieldOf().value).toBe("");
    expect(within(composerOf()!).getByRole("button", { name: "Attach files" })).toBeTruthy();
    await userEvent.click(screen.getByTestId("hex-acme-demo-101"));
    await waitFor(() => expect(composerOf()!.querySelector("form")!.dataset["item"]).toBe("acme-demo-101"));

    expect(toggleOf()!.getAttribute("aria-expanded")).toBe("true");
    expect(fieldOf().value).toBe("Keep the old label");
    expect(within(composerOf()!).getByRole("button", { name: "Attach files, 1 chosen" })).toBeTruthy();
  });

  test("a message on its way keeps its composer locked across an item switch, so it is written once", async () => {
    const app = mountApp({ fixture: seedWith({ items: { "acme-demo-102": OTHER_ITEM } }) });
    await panel();
    await openComposer();
    await userEvent.type(fieldOf(), "Keep the old label");
    const release = app.transport.hold();
    await userEvent.click(within(composerOf()!).getByRole("button", { name: "Send" }));
    await waitFor(() => expect(fieldOf().disabled).toBe(true));

    fireEvent.click(screen.getByTestId("hex-acme-demo-102"));
    await waitFor(() => expect(composerOf()).toBeNull());
    fireEvent.click(screen.getByTestId("hex-acme-demo-101"));
    await waitFor(() => expect(composerOf()).not.toBeNull());
    expect([fieldOf().disabled, fieldOf().value]).toEqual([true, "Keep the old label"]);
    fireEvent.submit(composerOf()!.querySelector("form")!);
    release();

    await waitFor(() => expect(toggleOf()!.getAttribute("aria-expanded")).toBe("false"));
    expect(written(app)).toHaveLength(1);
    expect(fieldOf().disabled).toBe(false);
    expect(fieldOf().value).toBe("");
  });

  test("a refused message stays in the composer and says why in the banner", async () => {
    const app = mountApp({ fixture: SEED, failNext: "io" });
    await panel();
    await openComposer();
    await userEvent.type(fieldOf(), "Keep the old label");

    await userEvent.click(within(composerOf()!).getByRole("button", { name: "Send" }));

    await waitFor(() => expect(screen.getByTestId("banner").textContent).toMatch(/^Message not sent: /));
    expect(written(app)).toHaveLength(1);
    expect(toggleOf()!.getAttribute("aria-expanded")).toBe("true");
    expect(fieldOf().value).toBe("Keep the old label");
    expect(fieldOf().disabled).toBe(false);
  });
});

describe("keyboard focus across a re-render of the item panel", () => {
  test("keeps it on the message toggle", async () => {
    mountApp({ fixture: SEED });
    const shown = await panel();
    const toggle = toggleOf()!;
    toggle.focus();

    // A click that does not move the focus (a fake click): the panel re-renders around it.
    fireEvent.click(within(shown).getByRole("button", { name: "Show history" }));

    expect(within(shown).getByRole("button", { name: "Hide history" })).toBeTruthy();
    expect(document.activeElement).toBe(toggle);
  });
});
