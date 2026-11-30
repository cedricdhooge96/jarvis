import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import inboxRequestJson from "../../../fixtures/samples/inbox-request.json";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import { SELECTED_KEY } from "./App";
import { atWindow, DESKTOP_WINDOW, mountApp, SAMPLES, seeded, unmountAll, wakeAt } from "./test-support";

afterEach(unmountAll);

type RequestEntry = Extract<InboxEntry, { kind: "request" }>;

/** The sample request with this id and these fields over it. */
function requestDoc(id: string, fields: Partial<RequestEntry> = {}): InboxEntry {
  return { id, ...(inboxRequestJson as Omit<RequestEntry, "id">), ...fields };
}

/** Item 101 with its open choice question, and these inbox docs. */
function seedWith(inbox: InboxEntry[]) {
  return seeded({ items: { "acme-demo-101": SAMPLES.item }, questions: { "acme-demo-101-1": SAMPLES.choice }, inbox });
}

const tldr = () => document.querySelector<HTMLElement>("[data-part=tldr]")!;
const question = () => document.querySelector<HTMLElement>("[data-part=question]")!;

/** Selects the request's cell, which the phone may fold away, and waits for its panel. */
async function selectRequest(id: string): Promise<HTMLElement> {
  fireEvent.click(await screen.findByTestId(`hex-request-${id}`));
  return screen.findByRole("region", { name: "Request" });
}

/** The panel's status line: the state word, then " · " and why. */
const statusOf = (panel: HTMLElement) => panel.children[1] as HTMLElement;

describe("request panel and hive count", () => {
  const PENDING = requestDoc("1-request", { type: "text", text: "Show the run duration in the export file" });
  const rejected = (id: string) => ({ ...PENDING, id, doneAt: wakeAt(-30_000), note: "No clone" }) as InboxEntry;

  test("shows the selected request in the TLDR panel", async () => {
    mountApp({ fixture: seedWith([PENDING]) });
    const panel = await selectRequest("1-request");

    expect(panel.parentElement).toBe(tldr());
    expect(panel.firstElementChild?.textContent).toBe("REQUEST · pending");
    expect(within(panel).getByText("Show the run duration in the export file").localName).toBe("p");
    const repo = within(panel).getByRole("link", { name: "acme/demo" });
    expect(repo.getAttribute("href")).toBe("https://github.com/acme/demo");
    const requested = panel.querySelector("ol li")!;
    expect(requested.querySelector("time")?.textContent).toMatch(/^\d\d:\d\d$/);
    expect(requested.querySelector("[data-part=words]")?.textContent).toBe("Requested");
  });

  test("shows a rejected request as rejected in the TLDR panel", async () => {
    mountApp({ fixture: seedWith([rejected("1-request")]) });
    const panel = await selectRequest("1-request");

    expect(panel.firstElementChild?.textContent).toBe("REQUEST · rejected");
  });

  // The names are a desktop's line: a phone lists every open card in its Needs you list instead (board 7.6).
  test("hides the items' questions while a request fills the panel, and names their items", async () => {
    await atWindow(DESKTOP_WINDOW, async () => {
      mountApp({ fixture: seedWith([PENDING]) });
      await screen.findByTestId("question-acme-demo-101-1");
      await selectRequest("1-request");

      expect(within(question()).queryByRole("article")).toBeNull();
      expect(within(question()).getByText("Open questions on").parentElement?.localName).toBe("p");
      expect(within(question()).getByRole("button", { name: "demo-101" })).toBeTruthy();
    });
  });

  test("counts the items and the pending requests in the hive label", async () => {
    mountApp({ fixture: seedWith([PENDING, rejected("2-request")]) });

    await waitFor(() => expect(document.querySelector("[data-part=hive-label] p")?.textContent).toBe("Hive · 1 item · 1 request"));
  });

  test("leaves the request count out without a pending request", async () => {
    mountApp({ fixture: seedWith([]) });

    await waitFor(() => expect(document.querySelector("[data-part=hive-label] p")?.textContent).toBe("Hive · 1 item"));
  });
});

describe("add tile", () => {
  const PENDING = requestDoc("1-request", { type: "text", text: "Fix the header on the run page please" });
  const REJECTED = requestDoc("3-request", {
    type: "text",
    text: "Fix the header on the run page please",
    doneAt: wakeAt(-30_000),
    note: "No clone of acme/other",
  });

  test("leaves the repository line out of the request panels when no repository is set", async () => {
    mountApp({ fixture: seedWith([requestDoc("1-request", { type: "text", repo: null, text: "Add a duration column" })]) });
    const panel = await selectRequest("1-request");

    const status = statusOf(panel);
    expect(status.localName).toBe("p");
    expect(status.firstElementChild?.textContent).toBe("PENDING");
    expect(status.textContent).toBe("PENDING · waits for Jarvis");
    expect(getComputedStyle(status).color).toBe("rgb(143, 166, 186)");
    expect(within(panel).queryByRole("link")).toBeNull();
    expect(panel.textContent).not.toMatch(/null/);
  });

  test("shows the note of a rejected request and deletes it on Dismiss", async () => {
    const app = mountApp({ fixture: seedWith([REJECTED]) });
    const panel = await selectRequest("3-request");

    expect(statusOf(panel).textContent).toBe("REJECTED · No clone of acme/other");
    expect(getComputedStyle(statusOf(panel)).color).toBe("rgb(255, 90, 102)");
    const dismiss = within(panel).getByRole("button", { name: "Dismiss" });
    expect(dismiss.dataset).toMatchObject({ action: "delete-request", request: "3-request" });
    expect(dismiss.parentElement).toBe(panel.lastElementChild);
    await userEvent.click(dismiss);

    await waitFor(() => expect(screen.queryByTestId("hex-request-3-request")).toBeNull());
    expect(app.transport.sent.filter((request) => request.type === "inbox.withdraw")).toMatchObject([{ id: "3-request" }]);
  });

  test("withdraws a pending request Jarvis has not taken by deleting its inbox doc", async () => {
    const app = mountApp({ fixture: seedWith([PENDING]) });
    const panel = await selectRequest("1-request");

    const withdraw = within(panel).getByRole("button", { name: "Withdraw" });
    expect(withdraw.dataset).toMatchObject({ action: "delete-request", request: "1-request" });
    await userEvent.click(withdraw);

    await waitFor(() => expect(screen.queryByTestId("hex-request-1-request")).toBeNull());
    expect(app.transport.sent.filter((request) => request.type === "inbox.withdraw")).toMatchObject([{ id: "1-request" }]);
  });

  test("keeps a request Jarvis took and asked about: no Withdraw, and a stale click deletes nothing", async () => {
    const asked = { ...PENDING, doneAt: wakeAt(-30_000), question: "repo-demo-1" } as InboxEntry;
    mountApp({ fixture: seedWith([asked]) });
    const panel = await selectRequest("1-request");

    expect(statusOf(panel).firstElementChild?.textContent).toBe("PENDING");
    expect(panel.querySelector('[data-action="delete-request"]')).toBeNull();
    unmountAll();

    // A click on a Withdraw drawn before Jarvis took the request: the engine refuses it.
    const stale = mountApp({ fixture: seedWith([PENDING]), failNext: "taken" });
    const shown = await selectRequest("1-request");
    await userEvent.click(within(shown).getByRole("button", { name: "Withdraw" }));

    await waitFor(() => expect(screen.getByTestId("banner").textContent).toBe("Withdraw not sent: Jarvis has taken the request"));
    expect(screen.getByTestId("hex-request-1-request")).toBeTruthy();
    expect(stale.transport.sent.filter((request) => request.type === "inbox.withdraw")).toHaveLength(1);
  });
});

describe("review findings", () => {
  const PENDING = requestDoc("1-request", { type: "text", text: "Show the run duration in the export file" });
  const REJECTED = { ...PENDING, doneAt: wakeAt(-30_000), note: "No clone" } as InboxEntry;

  test("shows no gates while a request is selected", async () => {
    mountApp({ fixture: seedWith([PENDING]) });
    await screen.findByTestId("gates-acme-demo-101");
    await selectRequest("1-request");

    expect(document.querySelector("[data-part=gates]")?.children).toHaveLength(0);
  });

  test("clears the selection and focuses the add tile after a request Dismiss", async () => {
    mountApp({ fixture: seedWith([REJECTED]) });
    const panel = await selectRequest("1-request");

    await userEvent.click(within(panel).getByRole("button", { name: "Dismiss" }));

    await waitFor(() => expect(document.activeElement).toBe(screen.getByTestId("hex-add")));
    expect(window.localStorage.getItem(SELECTED_KEY)).toBe("");
    expect(await screen.findByTestId("gates-acme-demo-101")).toBeTruthy();
  });
});
