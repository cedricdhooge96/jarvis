import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { page, userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import indexHtml from "../../index.html?raw";
import inboxRequestJson from "../../../fixtures/samples/inbox-request.json";
import questionTextJson from "../../../fixtures/samples/question-text.json";
import quickTaskGolden from "../../../fixtures/strip-quick-task.json" with { type: "json" };
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Item } from "../protocol/generated/Item";
import type { Question } from "../protocol/generated/Question";
import type { LiveBatch } from "../model/liveBatch";
import type { StepStrip } from "../protocol/generated/StepStrip";
import { STEPS } from "../model/strip";
import { HISTORY_COLLAPSED_KEY } from "./History";
import { atWindow, DESKTOP_WINDOW, FIXED_NOW, mountApp, PHONE_WINDOW, SAMPLES, seeded, unmountAll, wakeAt, type Mounted } from "./test-support";

afterEach(unmountAll);

const item = SAMPLES.item;

/** Item 101 with its open choice question, and these docs over them. */
function seedWith({ batch, items = {}, questions = {} }: { batch?: LiveBatch; items?: Record<string, Item>; questions?: Record<string, Question> } = {}) {
  return seeded({
    batch,
    items: { "acme-demo-101": item, ...items },
    questions: { "acme-demo-101-1": SAMPLES.choice, ...questions },
  });
}

const SEED = seedWith();

const tldr = () => document.querySelector<HTMLElement>("[data-part=tldr]")!;
const question = () => document.querySelector<HTMLElement>("[data-part=question]")!;
const panel = (name: string) => screen.findByRole("region", { name });
const select = (id: string) => fireEvent.click(screen.getByTestId(`hex-${id}`));

/** The inbox docs the HUD wrote. */
function written(app: Mounted): InboxDoc[] {
  return app.transport.sent.flatMap((request) => (request.type === "inbox.add" ? [request.doc] : []));
}

/** The "hh:mm" of a history key. */
const clock = (ms: number) => new Date(ms).toLocaleTimeString("en-US", { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });

describe("TLDR panel", () => {
  const otherItem: Item = {
    ...item,
    n: 100,
    title: "Sort the run list by date",
    tldr: "The run list has no sort order.",
    links: [{ label: "Issue #100", url: "https://github.com/acme/demo/issues/100" }],
  };
  const TWO_ITEMS = seedWith({ items: { "acme-demo-100": otherItem } });

  test("shows the first item with an open question when nothing is selected", async () => {
    mountApp({ fixture: TWO_ITEMS });
    const shown = await panel("Feature");

    expect(shown.parentElement).toBe(tldr());
    expect(shown.querySelector('[data-item="acme-demo-101"]')).not.toBeNull();
    expect(within(shown).getByRole("heading").textContent).toContain("Add the export button to the run list");
    expect(shown.textContent).toContain("The run list has no way to export its rows.");
    expect(within(shown).getByRole("link", { name: "PR #120" }).getAttribute("href")).toBe("https://github.com/acme/demo/pull/120");
  });

  // Parity M5 (boards 5.14, 5.1, 4.5): under the title the Item's chips, its links then its repository and its batch.
  test("the_panel_names_the_items_repository_and_batch", async () => {
    mountApp({ fixture: TWO_ITEMS });
    const shown = await panel("Feature");
    const batchName = TWO_ITEMS.hud.workspace?.batches["run"]?.name;
    expect(batchName).toBeTruthy();
    const chips = shown.querySelector<HTMLElement>("[data-part=item-chips]")!;
    expect([...chips.querySelectorAll("[data-part=repo], [data-part=batch]")].map((chip) => chip.textContent)).toEqual(["acme/demo", batchName]);
    expect(getComputedStyle(chips.querySelector("[data-part=batch]")!).textTransform).toBe("uppercase");
  });

  // Parity M6 (board 4.5, Ruling R48): after the rating, one line of size, risk, the proposed flow, the model and the machine.
  test("a_rated_item_waiting_to_start_shows_its_rating_line", async () => {
    const waiting: Item = {
      ...otherItem,
      class: "todo",
      worker: null,
      pr: null,
      tier: "c2/high",
      startOn: { tier: null, host: "This machine" },
      rating: { ...(item.rating ?? {}), tier: "c2/high", signals: { size: "one", clarity: "exact", novelty: "extend", risk: "none", tests: "present" } } as Item["rating"],
    };
    mountApp({ fixture: seedWith({ items: { "acme-demo-100": waiting } }) });
    await panel("Feature");
    select("acme-demo-100");
    await waitFor(() => expect(tldr().querySelector("[data-part=rating-line]")?.textContent).toBe("size small · risk low · flow Feature (proposed) · model sonnet · machine This machine"));
    // The line says the model: no Tier line repeats it.
    expect(tldr().querySelector("[data-part=tier]")).toBeNull();
  });

  test("shows the selected item", async () => {
    mountApp({ fixture: TWO_ITEMS });
    await panel("Feature");

    select("acme-demo-100");

    await waitFor(() => expect(tldr().textContent).toContain("Sort the run list by date"));
    expect(tldr().textContent).toContain("The run list has no sort order.");
  });

  // Plan 3A Task 13 (3A-U1): the cherry-pick Item's panel names its PR and the branch.
  test("the panel names the cherry-pick PR", async () => {
    const picking: Item = {
      ...otherItem,
      class: "cherry-pick",
      worker: null,
      pr: { number: 38, review: null, gates: ["ok", "ok", "wait", "na"] },
      history: { "1793534400100": "cherry-pick of PR #100 onto release/12" },
    };
    mountApp({ fixture: seedWith({ items: { "acme-demo-100": picking } }) });
    await panel("Feature");

    select("acme-demo-100");

    await waitFor(() => expect(tldr().textContent).toContain("cherry-pick PR #38 onto release/12"));
    // R9: a cherry-pick keeps no word of its own; its cell is its PR's (R8: its review gate waits on a reviewer).
    expect(screen.getByTestId("hex-acme-demo-100").textContent).toContain("WAITING FOR");
  });

  test("leaves the item box out of the card of the shown item", async () => {
    mountApp({ fixture: SEED });
    const card = await screen.findByTestId("question-acme-demo-101-1");

    // The card's item box would repeat the panel's type and description.
    expect(card.textContent).not.toContain("The run list has no way to export its rows.");
    expect(card.textContent).not.toContain("FEATURE");
    expect(card.textContent).toContain("The run list already puts");
  });

  // A desktop's line: a phone lists every open card in its Needs you list instead (board 7.6).
  test("shows only the selected item's questions, and names the items whose questions it hides", async () => {
    await atWindow(DESKTOP_WINDOW, async () => {
      const app = mountApp({ fixture: TWO_ITEMS });
      await screen.findByTestId("question-acme-demo-101-1");

      select("acme-demo-100");
      await waitFor(() => expect(screen.queryByTestId("question-acme-demo-101-1")).toBeNull());
      expect(question().textContent).toContain("No open question on this item.");
      const elsewhere = within(question()).getByText("Open questions on").parentElement!;
      expect(elsewhere.localName).toBe("p");
      const name = within(elsewhere).getByRole("button", { name: "demo-101" });
      expect(name.dataset).toMatchObject({ action: "select", item: "acme-demo-101" });
      expect(elsewhere.children).toHaveLength(2);

      await userEvent.click(name);
      await screen.findByTestId("question-acme-demo-101-1");
      expect(within(question()).queryByText("Open questions on")).toBeNull();
      expect(screen.getByTestId("hex-acme-demo-101").getAttribute("aria-pressed")).toBe("true");
      expect(app.transport.sent).toEqual([]);
    });
  });

  test("the line of the other Items' open Questions sits right above the first card", async () => {
    mountApp();
    const first = await screen.findByTestId("question-acme-demo-101-5");
    const elsewhere = within(question()).getByText("Open questions on").parentElement!;
    const cards = [...question().querySelectorAll("[data-testid^='question-']")];
    expect(cards[0]).toBe(first);
    expect(elsewhere.nextElementSibling).toBe(first);
  });

  test("shows no panel without items", async () => {
    mountApp({ fixture: seeded() });
    await screen.findByText("No open question.");

    expect(tldr().children).toHaveLength(0);
    expect(getComputedStyle(tldr()).display).toBe("none");
  });
});

describe("history and type", () => {
  test("shows the item type before the title, and names the panel by it", async () => {
    mountApp({ fixture: seedWith({ items: { "acme-demo-101": { ...item, type: "Bug" } } }) });
    const shown = await panel("Bug");

    const title = within(shown).getByRole("heading");
    expect(title.firstElementChild?.textContent).toBe("BUG");
    expect(shown.localName).toBe("section");
    expect(shown.tabIndex).toBe(-1);
    expect(shown.hasAttribute("data-focus-home")).toBe(true);
  });

  test("shows and announces no TLDR word", async () => {
    const TWO_OPEN = seedWith({ questions: { "acme-demo-101-2": { ...(questionTextJson as Question), askedAt: "2026-10-28T09:31:00Z" } } });
    mountApp({ fixture: TWO_OPEN });
    await panel("Feature");

    expect(tldr().textContent + question().textContent).not.toMatch(/TLDR/);
    expect(indexHtml).not.toMatch(/TLDR/);
  });

  test("shows ISSUE before the title without a type", async () => {
    const { type, ...untyped } = item;
    mountApp({ fixture: seedWith({ items: { "acme-demo-101": untyped as Item } }) });
    const shown = await panel("Issue");

    expect(type).toBe("Feature");
    expect(within(shown).getByRole("heading").firstElementChild?.textContent).toBe("ISSUE");
    expect(shown.hasAttribute("data-focus-home")).toBe(true);
  });

  test("shows the history under the TLDR, the newest last", async () => {
    mountApp({ fixture: SEED });
    const shown = await panel("Feature");

    expect(within(shown).getByText(/^History · last \d\d:\d\d$/)).toBeTruthy();
    const list = shown.querySelector("ol")!;
    const lines = [...list.children].map((line) => [line.querySelector("time")?.textContent, line.querySelector("[data-part=words]")?.textContent]);
    expect(lines).toEqual(
      Object.entries(item.history)
        .toSorted(([left], [right]) => Number(left) - Number(right))
        .map(([ms, line]) => [clock(Number(ms)), line]),
    );
    // A space between the time, the mark's place (none on these lines) and the line.
    expect(list.firstElementChild?.textContent).toBe(`${lines[0]?.[0]}  ${lines[0]?.[1]}`);
  });

  test("scrolls the history to the newest line when it changes, and only then", async () => {
    // The desktop caps the list's height, so it scrolls there.
    const size = [window.innerWidth, window.innerHeight] as const;
    await page.viewport(1440, 900);
    try {
      window.localStorage.setItem(HISTORY_COLLAPSED_KEY, "false");
      const many = Object.fromEntries(Array.from({ length: 8 }, (_, index) => [String(1793175120000 + index * 60_000), `step ${index}`]));
      const app = mountApp({
        fixture: seedWith({
          items: { "acme-demo-101": { ...item, history: many }, "acme-demo-100": { ...item, n: 100, history: many } },
        }),
      });
      const shown = await panel("Feature");
      const list = () => screen.getByRole("list", { name: "History" });
      await waitFor(() => expect(list().scrollHeight).toBeGreaterThan(list().clientHeight));
      list().scrollTop = 0;

      // A snapshot that re-renders the panel with the same lines leaves the list where the viewer put it.
      act(() => app.transport.apply({ items: { "acme-demo-101": { title: "Export, renamed" } } }));
      await waitFor(() => expect(within(shown).getByRole("heading").textContent).toContain("Export, renamed"));
      const unchanged = list().scrollTop;
      select("acme-demo-100");
      await waitFor(() => expect(within(tldr()).getByRole("link", { name: "Issue #100" })).toBeTruthy());

      expect(unchanged).toBe(0);
      expect(list().scrollTop + list().clientHeight).toBeGreaterThanOrEqual(list().scrollHeight - 1);
    } finally {
      await page.viewport(...size);
    }
  });

  test("leaves the history out for an item without one and without an agent", async () => {
    const todo: Item = { ...item, class: "todo", worker: null, pr: null, history: {} };
    mountApp({ fixture: seedWith({ items: { "acme-demo-101": todo } }) });
    const shown = await panel("Feature");

    expect(shown.textContent).not.toMatch(/History/);
  });
});

describe("type and status", () => {
  test("puts the item type as a badge just before the title", async () => {
    mountApp({ fixture: SEED });
    const shown = await panel("Feature");

    const title = shown.firstElementChild!;
    expect(title.localName).toBe("h2");
    expect(title.firstElementChild?.localName).toBe("span");
    expect(title.firstElementChild?.textContent).toBe("FEATURE");
    expect(screen.queryByRole("link", { name: "FEATURE" })).toBeNull();
  });

  test("shows an item without a PR its state and reason in the panel, after the links, and nothing under the reactor", async () => {
    const blocked: Item = { ...item, class: "blocked", worker: null, pr: null, next: "needs a staging token" };
    mountApp({ fixture: seeded({ items: { "acme-demo-101": blocked } }) });
    const shown = await panel("Feature");

    expect(document.querySelector("[data-part=gates]")?.children).toHaveLength(0);
    const status = shown.querySelector(".panel-status")!;
    expect(status.previousElementSibling?.querySelector("a")).not.toBeNull();
    expect([...status.children].map((part) => [part.localName, part.textContent])).toEqual([
      ["span", "BLOCKED"],
      ["p", "needs a staging token"],
    ]);
    expect(getComputedStyle(status.firstElementChild!).color).toBe("rgb(255, 90, 102)");
  });

  // P5-R39: an Item whose clone failed says where and why, HELD · CLONE FAILED, with Try again on that machine, as
  // Settings › Repositories › Machines offers it.
  test("an item whose clone failed shows its reason and Try again on that machine", async () => {
    const line = "clone failed on This machine: Repository not found";
    const held: Item = { ...item, class: "todo", worker: null, pr: null, next: line };
    const app = mountApp({
      fixture: seeded({
        items: { "acme-demo-101": held },
        repos: { "acme/demo": { state: "confirmed", proposal: null, connectedAt: "2026-11-28T09:00:00.000Z" } },
        holds: [{ item: "acme-demo-101", reason: line, wait: "cloneFailed" }],
      }),
    });
    app.transport.setRepoFacts({ "acme/demo": { access: "write", clones: [{ host: "This machine", state: { kind: "failed", reason: "Repository not found" } }] } });
    const shown = await panel("Feature");
    await waitFor(() => expect(shown.querySelector(".panel-status")?.textContent).toContain(line));
    const again = await within(shown).findByRole("button", { name: "Try again on This machine" });
    await userEvent.click(again);
    await waitFor(() => expect(app.transport.sent.some((request) => request.type === "repo.clone" && request.repo === "acme/demo" && request.host === "This machine")).toBe(true));
  });

  // Item 15 of the improvements: a Worker whose start has not landed (no host yet) keeps the working word and
  // colour; its card pulses and says so. Once its host lands the card stands still and the Worker is on it.
  test("an item whose Worker is starting pulses its state and says starting a worker, until the start lands", async () => {
    // The engine names the machine when it sends the start, and says the start is in flight until its row shows (R14).
    const starting: Item = { ...item, class: "todo", worker: { state: "working", port: 3101, host: "This machine" }, pr: null, next: "" };
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-101": starting }, startsInFlight: ["acme-demo-101"] }) });
    const shown = await panel("Feature");

    const status = shown.querySelector(".panel-status")!;
    expect([...status.children].map((part) => part.textContent)).toEqual(["STARTING", "starting a worker"]);
    expect(getComputedStyle(status.firstElementChild!).animationName).toBe("state-fade");
    expect(screen.getByTestId("hex-acme-demo-101").parentElement?.dataset["word"]).toBe("STARTING");

    // Task 17 M10: no agent runs yet, so neither Retry nor Stop the agent shows; Skip does.
    expect(shown.querySelector('[data-type="retry"]')).toBeNull();
    expect(shown.querySelector('[data-type="stopAgent"]')).toBeNull();
    expect(shown.querySelector('[data-type="skip"]')).not.toBeNull();

    act(() => app.transport.setStartsInFlight([]));
    await waitFor(() => expect(status.lastElementChild?.textContent).toBe("a worker is on it"));
    expect(getComputedStyle(status.firstElementChild!).animationName).toBe("none");
    expect(screen.getByTestId("hex-acme-demo-101").parentElement?.dataset["word"]).toBe("WORKING");
    await waitFor(() => expect(shown.querySelector('[data-type="stopAgent"]')).not.toBeNull());
    expect(shown.querySelector('[data-type="retry"]')).not.toBeNull();
  });
});

describe("keyboard focus across a re-render of the item panel", () => {
  test("keeps it on the history +/− toggle", async () => {
    mountApp({ fixture: SEED });
    const toggle = await screen.findByRole("button", { name: "Show history" });
    toggle.focus();

    await userEvent.click(toggle);
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Hide history" }));
    await userEvent.click(toggle);

    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Show history" }));
  });

  test("keeps it on Retry and Skip, and in the panel once the pressed one is queued", async () => {
    const blocked: Item = { ...item, class: "blocked", worker: null, pr: null };
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-101": blocked } }) });
    const shown = await panel("Feature");
    const skip = within(shown).getByRole("button", { name: "Skip" });
    const retry = within(shown).getByRole("button", { name: "Retry" });

    skip.focus();
    act(() => app.transport.apply({ items: { "acme-demo-101": { title: "Export, renamed" } } }));
    await waitFor(() => expect(within(shown).getByRole("heading").textContent).toContain("Export, renamed"));
    expect(document.activeElement).toBe(skip);

    retry.focus();
    await userEvent.click(retry);

    await waitFor(() => expect(retry.textContent).toBe("Retry queued"));
    await waitFor(() => expect(document.activeElement).toBe(shown));
  });
});

test("offers Retry and Skip for a blocked item and writes the command for it", async () => {
  const blocked: Item = { ...item, class: "blocked", worker: null, pr: null };
  const app = mountApp({ fixture: seeded({ items: { "acme-demo-101": blocked } }) });
  const shown = await panel("Feature");

  expect(shown.querySelector(".panel-status")?.firstElementChild?.textContent).toBe("BLOCKED");
  const actions = within(shown).getByRole("button", { name: "Retry" }).parentElement!;
  expect(actions.lastElementChild).toBe(within(shown).getByRole("button", { name: "Skip" }));
  expect(within(shown).getByRole("button", { name: "Retry" }).dataset).toMatchObject({ action: "command", type: "retry", item: "acme-demo-101" });
  await userEvent.click(within(shown).getByRole("button", { name: "Retry" }));

  await waitFor(() => expect(within(shown).getByRole("button", { name: "Retry queued" })).toBeTruthy());
  expect((within(shown).getByRole("button", { name: "Retry queued" }) as HTMLButtonElement).disabled).toBe(true);
  expect(written(app).map((doc) => (doc.kind === "command" ? [doc.type, doc.item] : [doc.kind]))).toEqual([["retry", "acme-demo-101"]]);
});

test("says Retry is queued from the press on, and a second press while it is on its way sends nothing", async () => {
  const blocked: Item = { ...item, class: "blocked", worker: null, pr: null };
  const app = mountApp({ fixture: seeded({ items: { "acme-demo-101": blocked } }) });
  const shown = await panel("Feature");
  const release = app.transport.hold();
  const retry = within(shown).getByRole("button", { name: "Retry" }) as HTMLButtonElement;

  fireEvent.click(retry);
  fireEvent.click(retry);

  await waitFor(() => expect([retry.textContent, retry.disabled]).toEqual(["Retry queued", true]));
  act(release);
  await waitFor(() => expect(written(app)).toHaveLength(1));
  expect(written(app).map((doc) => (doc.kind === "command" ? [doc.type, doc.item] : [doc.kind]))).toEqual([["retry", "acme-demo-101"]]);
});

test("keeps Retry queued when the panel leaves for a request and comes back while it is on its way", async () => {
  const blocked: Item = { ...item, class: "blocked", worker: null, pr: null };
  const request = { id: "1-request", ...(inboxRequestJson as object) } as InboxEntry;
  const app = mountApp({ fixture: seeded({ items: { "acme-demo-101": blocked }, inbox: [request] }) });
  const release = app.transport.hold();
  await userEvent.click(within(await panel("Feature")).getByRole("button", { name: "Retry" }));

  fireEvent.click(await screen.findByTestId("hex-request-1-request"));
  await screen.findByRole("region", { name: "Request" });
  select("acme-demo-101");
  const retry = within(await panel("Feature")).getByRole("button", { name: /^Retry/ }) as HTMLButtonElement;
  fireEvent.click(retry);

  expect([retry.textContent, retry.disabled]).toEqual(["Retry queued", true]);
  act(release);
  await waitFor(() => expect(written(app)).toHaveLength(1));
});

test("shows the note Jarvis took a blocked item's Retry with", async () => {
  const blocked: Item = { ...item, class: "blocked", worker: null, pr: null, history: {} };
  const note = "still no local clone of acme/demo: add a clone folder in Settings, Hosts";
  const taken = {
    id: "1793352900000-command-r",
    kind: "command",
    type: "retry",
    item: "acme-demo-101",
    at: "2026-10-28T09:35:00Z",
    doneAt: "2026-10-28T09:35:01Z",
    note,
  } as const;
  mountApp({ fixture: seeded({ items: { "acme-demo-101": blocked }, inbox: [taken] }) });
  const shown = await panel("Feature");

  const shownNote = shown.querySelector<HTMLElement>("[data-part=command-note]");
  expect(shownNote?.textContent).toBe(note);
  expect(within(shown).getByRole("button", { name: "Retry" })).toBeTruthy();
});

describe("final review", () => {
  test("selects the first cell in hive order when nothing is stored", async () => {
    mountApp({
      fixture: seeded({
        items: {
          "acme-demo-100": { ...item, n: 100, worker: { state: "blocked", port: 3100 } },
          "acme-demo-102": { ...item, n: 102 },
        },
        questions: { "acme-demo-102-1": { ...SAMPLES.choice, item: "acme-demo-102" } },
      }),
    });

    await waitFor(() => expect(screen.getByTestId("hex-acme-demo-102").getAttribute("aria-pressed")).toBe("true"));
    expect(await screen.findByTestId("gates-acme-demo-102")).toBeTruthy();
    expect(within(tldr()).getByRole("link", { name: "Issue #102" })).toBeTruthy();
  });

  test("shows the TLDR of the selected cell", async () => {
    mountApp({ fixture: seedWith({ items: { "acme-demo-100": { ...item, n: 100, title: "Sort the run list by date" } } }) });
    await panel("Feature");

    select("acme-demo-100");

    expect(await screen.findByTestId("gates-acme-demo-100")).toBeTruthy();
    expect(screen.getByTestId("hex-acme-demo-100").getAttribute("aria-pressed")).toBe("true");
    expect(within(tldr()).getByRole("heading").textContent).toContain("Sort the run list by date");
  });
});

describe("review findings", () => {
  test("lets the keyboard reach the history list", async () => {
    mountApp({ fixture: SEED });
    const shown = await panel("Feature");

    const list = shown.querySelector("ol")!;
    expect(list.tabIndex).toBe(0);
    expect(list.getAttribute("aria-label")).toBe("History");
    expect(within(shown).getByRole("button", { name: "Show history" }).getAttribute("aria-controls")).toBe(list.id);
  });
});

describe("links and brief", () => {
  const figma = { label: "Figma", url: "https://figma.com/file/x" };

  test("the panel shows the derived issue and PR links before the item's own", async () => {
    mountApp({ fixture: seedWith({ items: { "acme-demo-101": { ...item, links: [figma] } } }) });
    const shown = await panel("Feature");

    expect(within(shown).getAllByRole("link").map((link) => link.getAttribute("href"))).toEqual([
      "https://github.com/acme/demo/issues/101",
      "https://github.com/acme/demo/pull/120",
      "https://figma.com/file/x",
    ]);
  });

  test("shows each link as a badge: its kind and number, or its whole label and an arrow", async () => {
    mountApp({ fixture: seedWith({ items: { "acme-demo-101": { ...item, links: [figma] } } }) });
    const shown = await panel("Feature");

    const pr = within(shown).getByRole("link", { name: "PR #120" });
    expect([...pr.children].map((part) => part.textContent)).toEqual(["PR", "#120"]);
    const own = within(shown).getByRole("link", { name: "Figma" });
    expect([...own.children].map((part) => part.localName)).toEqual(["span", "svg"]);
    expect(own.firstElementChild?.textContent).toBe("Figma");
  });

  test("keeps what follows a link's number as a note on its badge", async () => {
    const merged = { label: "PR #5072 (components, merged)", url: "https://github.com/acme/components/pull/5072" };
    mountApp({ fixture: seedWith({ items: { "acme-demo-101": { ...item, links: [merged] } } }) });
    const shown = await panel("Feature");

    const badge = within(shown).getByRole("link", { name: "PR #5072 (components, merged)" });
    expect([...badge.children].map((part) => [part.textContent, part.getAttribute("aria-hidden")])).toEqual([
      ["PR", "true"],
      ["#5072", "true"],
      ["components, merged", "true"],
    ]);
  });

  test("cuts the description to three lines behind More, and More opens it for that item only", async () => {
    // A phone's column cuts the sample's four sentences.
    mountApp({ fixture: seedWith({ items: { "acme-demo-100": { ...item, n: 100 } } }) });
    const shown = await panel("Feature");
    const more = await within(shown).findByRole("button", { name: "More ▾" });
    const text = shown.querySelector<HTMLElement>(`#${more.getAttribute("aria-controls")}`)!;
    expect(more.dataset).toMatchObject({ action: "toggle-brief", item: "acme-demo-101" });
    expect(more.getAttribute("aria-expanded")).toBe("false");
    expect(text.scrollHeight).toBeGreaterThan(text.clientHeight);
    expect(text.parentElement?.hasAttribute("data-open")).toBe(false);

    await userEvent.click(more);

    const less = within(shown).getByRole("button", { name: "Less ▴" });
    expect(less.getAttribute("aria-expanded")).toBe("true");
    expect(text.parentElement?.hasAttribute("data-open")).toBe(true);
    expect(text.scrollHeight).toBe(text.clientHeight);

    select("acme-demo-100");
    await waitFor(() => expect(within(shown).getByRole("button", { name: "More ▾" }).dataset["item"]).toBe("acme-demo-100"));
    expect(shown.querySelector("[data-open]")).toBeNull();
  });
});

// Rater plan Task 11 (spec §2, A10): "Plan first" on a rated Item before its start.
describe("Plan first", () => {
  const RATED_AT = "2026-10-28T08:00:00.000Z";
  /** Item 101 rated `todo` with no Worker nor PR; its rating says `plan`. */
  const rated = (plan: "none" | "needed", fields: Partial<Item> = {}): Item => ({
    ...item,
    class: "todo",
    worker: null,
    pr: null,
    ratedAt: RATED_AT,
    rating: { plan, planReason: plan === "needed" ? "A new flow across the list and the export." : "" } as Item["rating"],
    ...fields,
  });
  const toggle = (shown: HTMLElement) => within(shown).getByRole("switch", { name: /Plan first/ });

  test("plan_first_follows_the_rating_until_a_command", async () => {
    const app = mountApp({ fixture: seedWith({ items: { "acme-demo-101": rated("needed") } }) });
    const shown = await panel("Feature");

    expect(toggle(shown).getAttribute("aria-checked")).toBe("true");
    expect(shown.querySelector("[data-part=plan-first]")?.textContent).toContain("the rating");
    expect(shown.querySelector("[data-part=plan-reason]")?.textContent).toBe("A new flow across the list and the export.");

    await userEvent.click(toggle(shown));

    await waitFor(() =>
      expect(written(app).filter((doc) => doc.kind === "command")).toEqual([expect.objectContaining({ kind: "command", type: "plan", item: "acme-demo-101", on: false })]),
    );
  });

  test("the newest taken plan command wins over the rating", async () => {
    const taken = { id: "1793178000000-command-plan", kind: "command", type: "plan", item: "acme-demo-101", on: false, at: "2026-10-28T09:00:00.000Z", doneAt: "2026-10-28T09:00:01.000Z", note: null } as InboxEntry;
    mountApp({ fixture: { ...seedWith({ items: { "acme-demo-101": rated("needed") } }), inbox: [taken] } });
    const shown = await panel("Feature");

    expect(toggle(shown).getAttribute("aria-checked")).toBe("false");
    expect(shown.querySelector("[data-part=plan-first]")?.textContent).toContain("set here");
  });

  test("the_toggle_is_disabled_once_the_item_started", async () => {
    mountApp({ fixture: seedWith({ items: { "acme-demo-101": rated("needed", { class: "in-review", worker: { state: "working", port: 3101 } }) } }) });
    const shown = await panel("Feature");

    expect(toggle(shown).hasAttribute("disabled")).toBe(true);
    expect(shown.querySelector("[data-part=plan-first]")?.textContent).toContain("the Item has started");
  });

  test("while the planner runs, the toggle stays", async () => {
    mountApp({ fixture: seedWith({ items: { "acme-demo-101": rated("needed", { worker: { state: "working", port: null, role: "plan" } }) } }) });
    const shown = await panel("Feature");

    expect(toggle(shown).hasAttribute("disabled")).toBe(false);
  });

  test("the panel names the Tier in the provider's words, and the rated one when the engine clamped it", async () => {
    const clamped = rated("none", { tier: "c2/high", rating: { ...rated("none").rating!, tier: "c3/high" } });
    mountApp({ fixture: seedWith({ items: { "acme-demo-101": clamped } }) });
    const shown = await panel("Feature");

    expect(shown.querySelector("[data-part=tier]")?.textContent).toBe("Tier: sonnet, high (rated opus, high)");
  });

  test("an Item with no rating has no toggle", async () => {
    mountApp({ fixture: SEED });
    const shown = await panel("Feature");

    expect(within(shown).queryByRole("switch", { name: /Plan first/ })).toBeNull();
  });
});

// Parity fix 13: on a phone the title wrapped right after the type chip ("FEATURE Show the / solver version in the
// header"), balanced into two short lines. It flows: the chip inline, the title filling the chip's line, then under.
test("on a phone the panel title fills the type chip's line before it wraps", async () => {
  await atWindow(PHONE_WINDOW, async () => {
    const title = "Show the solver version in the header";
    mountApp({ fixture: seeded({ items: { "acme-demo-101": { ...item, title } }, questions: {} }) });
    const heading = await screen.findByRole("heading", { name: new RegExp(title) });
    const text = [...heading.childNodes].find((node) => node.nodeType === Node.TEXT_NODE)!;
    const range = document.createRange();
    range.selectNodeContents(text);
    const lines = [...range.getClientRects()];
    const box = heading.getBoundingClientRect();
    expect(lines.length).toBeGreaterThan(1);
    // The chip's line is full: its words reach within a word's width of the heading's right edge.
    expect(box.right - lines[0]!.right).toBeLessThan(64);
  });
});

// User-flow P2 Task 14 (board 5.14, D7): the step strip under the Item's chips.
describe("the step strip", () => {
  const STEP_ORDER = ["issue", "rate", "start", "claim", "design", "plan", "workspace", "implement", "checks", "review", "qa", "publish", "follow", "merge", "afterMerge", "cleanUp"] as const;
  /** The engine's strip at `step`: the steps before it done (design skipped), `step` as `mark`, the rest next. */
  const stripAt = (step: (typeof STEP_ORDER)[number], mark: "current" | "yours" | "failed" = "current", extra: Partial<NonNullable<StepStrip["current"]>> = {}): StepStrip => ({
    marks: STEP_ORDER.map((name, index) => ({ key: name, number: STEPS[name].number, mark: name === step ? mark : index < STEP_ORDER.indexOf(step) ? (name === "design" ? "skipped" : "done") : "next" })),
    current: { step, agent: "gh-101", model: "sonnet", machine: "WSL Ubuntu", since: wakeAt(-14 * 60_000), ...extra },
  });
  const working: Item = { ...item, class: "todo", worker: { state: "working", port: 3101 }, pr: null, next: "" };

  test("the_current_box_names_agent_model_machine_and_minutes", async () => {
    mountApp({ fixture: seeded({ items: { "acme-demo-101": working }, strips: { "acme-demo-101": stripAt("implement") } }) });
    const shown = await panel("Feature");
    const strip = within(shown).getByRole("group", { name: "Step strip" });

    expect(within(strip).getAllByRole("button")).toHaveLength(16);
    expect(within(strip).getByRole("button", { name: "step 7 Implement, tests first current" })).toBeTruthy();
    const box = strip.querySelector("[data-part=step-box]")!;
    expect([...box.children].map((part) => part.textContent)).toEqual(["Step 7 · Implement, tests first", "gh-101 · sonnet · WSL Ubuntu · 14 min on this step"]);
    // Under the Item's chips (the links), before its state and history.
    expect(strip.previousElementSibling?.querySelector("a")).not.toBeNull();
  });

  test("an Item the engine sent no strip for shows none", async () => {
    mountApp({ fixture: seeded({ items: { "acme-demo-101": working } }) });
    const shown = await panel("Feature");

    expect(within(shown).queryByRole("group", { name: "Step strip" })).toBeNull();
  });

  test("a_failed_step_is_red_and_retry_is_first", async () => {
    const blocked: Item = { ...item, class: "blocked", worker: null, pr: null, next: "the checks failed" };
    mountApp({ fixture: seeded({ items: { "acme-demo-101": blocked }, strips: { "acme-demo-101": stripAt("checks", "failed") } }) });
    const shown = await panel("Feature");
    const failed = within(shown).getByRole("button", { name: "step 8 Checks failed" });

    expect(getComputedStyle(failed.querySelector("[data-shape=ring]")!).stroke).toBe("rgb(255, 90, 102)");
    expect(getComputedStyle(shown.querySelector("[data-part=step-box]")!).borderTopColor).toBe("rgb(255, 90, 102)");
    // The commands keep today's set; Retry is the first of them, then Skip.
    const commands = within(shown).getAllByRole("button").filter((button) => button.dataset["action"] === "command");
    expect(commands.map((button) => button.dataset["type"])).toEqual(["retry", "skip"]);
    expect(within(shown).getByText("BLOCKED")).toBeTruthy();
  });

  test("a plan card's step is gold, the box says so", async () => {
    mountApp({ fixture: seeded({ items: { "acme-demo-101": working }, strips: { "acme-demo-101": stripAt("plan", "yours", { agent: null, model: null, machine: null }) } }) });
    const shown = await panel("Feature");

    expect(within(shown).getByRole("button", { name: "step 5 Plan needs you" })).toBeTruthy();
    expect(shown.querySelector("[data-part=step-box]")?.textContent).toBe("Step 5 · Plan14 min on this step");
  });
});

// User-flow P4 Task 16 (board 5.14): the strip reads the Item's own flow, its own steps and a step switched off.
describe("the strip per flow", () => {
  const working: Item = { ...item, class: "todo", worker: { state: "working", port: 3101 }, pr: null, next: "" };
  const AT = "2026-11-22T09:00:00.000Z";
  const OWN = { id: "o1", point: "afterImplement", kind: { kind: "command", command: "pnpm audit --prod" }, name: "Audit", settings: { on: true, decides: "automatic", model: null, instructions: null, prompt: null, runWhen: { kind: "always" }, ifFails: "stop", options: { kind: "none" } } };
  const flowsDoc = { id: "1-flows-demo", kind: "flows", repo: "acme/demo", layer: { shared: null, flows: { feature: { name: null, kind: null, steps: {}, own: [OWN] } }, labelRules: null, deleted: [] }, restores: null, imported: false, at: AT, doneAt: AT, note: null } as unknown as InboxEntry;
  const mark = (key: string, number: string, state: StepStrip["marks"][number]["mark"]) => ({ key, number, mark: state });

  test("a_switched_off_step_is_struck_in_the_strip", async () => {
    const strip: StepStrip = { marks: [mark("issue", "1", "done"), mark("rate", "2", "done"), mark("start", "3", "done"), mark("claim", "4", "skipped"), mark("implement", "7", "current")], current: { step: "implement", agent: "gh-101", model: "sonnet", machine: "WSL Ubuntu", since: wakeAt(-60_000) } };
    mountApp({ fixture: seeded({ items: { "acme-demo-101": working }, strips: { "acme-demo-101": strip } }) });
    const shown = await panel("Feature");
    const off = within(shown).getByRole("button", { name: "step 4 Claim on the board skipped" });
    expect(off.dataset["mark"]).toBe("skipped");
    expect(off.querySelector("[data-shape=strike]")).not.toBeNull();
  });

  test("an_own_step_is_a_mark_7a", async () => {
    const strip: StepStrip = {
      marks: [mark("implement", "7", "current"), mark("o1", "7a", "next"), mark("checks", "8", "next")],
      current: { step: "implement", agent: "gh-101", model: "sonnet", machine: "WSL Ubuntu", since: wakeAt(-60_000) },
    };
    mountApp({ fixture: seeded({ items: { "acme-demo-101": { ...working, flow: "feature" } }, strips: { "acme-demo-101": strip }, inbox: [flowsDoc] }) });
    const shown = await panel("Feature");
    const strip7a = within(shown).getByRole("button", { name: "step 7a Audit next" });
    expect(strip7a.querySelector("[data-part=number]")?.textContent).toBe("7a");
  });

  test("a_research_item_shows_its_own_steps", async () => {
    const strip: StepStrip = {
      marks: [mark("issue", "1", "done"), mark("rate", "2", "done"), mark("start", "3", "done"), mark("claim", "4", "skipped"), mark("investigate", "R1", "current"), mark("report", "R2", "next"), mark("cleanUp", "15", "next")],
      current: { step: "investigate", agent: "gh-101", model: "opus", machine: "WSL Ubuntu", since: wakeAt(-60_000) },
    };
    mountApp({ fixture: seeded({ items: { "acme-demo-101": { ...working, flow: "research" } }, strips: { "acme-demo-101": strip } }) });
    const shown = await panel("Feature");
    const group = within(shown).getByRole("group", { name: "Step strip" });
    // The heading names the Item's flow, not its issue type; the marks are Research's seven.
    expect(group.textContent).toContain("Step strip · flow Research");
    expect(within(group).getAllByRole("button").map((button) => button.getAttribute("aria-label"))).toEqual([
      "step 1 Read or create the issue done",
      "step 2 Rate and ask done",
      "step 3 Start done",
      "step 4 Claim on the board skipped",
      "step R1 Investigate current",
      "step R2 Report next",
      "step 15 Clean up next",
    ]);
    expect(group.querySelector("[data-part=step-box]")?.firstElementChild?.textContent).toBe("Step R1 · Investigate");
  });

  test("a_quick_task_strip_matches_board_5_8", async () => {
    // The engine's golden strip of a Quick task from Describe at Implement (`fixtures/strip-quick-task.json`, written by
    // `domain::step_strip`'s test): no issue (1 skipped), no claim, plan, QA or after-the-merge, 4b off.
    const QUICK_TASK = quickTaskStrip();
    mountApp({ fixture: seeded({ items: { "acme-demo-101": { ...working, flow: "quick-task" } }, strips: { "acme-demo-101": QUICK_TASK } }) });
    const shown = await panel("Feature");
    const group = within(shown).getByRole("group", { name: "Step strip" });
    expect(group.textContent).toContain("Step strip · flow Quick task");
    const marks = within(group).getAllByRole("button");
    // Board 5.8's struck rows: 1, 4, 5, 10 and 14 (and 4b, which the board leaves out).
    const struck = marks.filter((each) => each.querySelector("[data-shape=strike]") !== null).map((each) => each.getAttribute("aria-label"));
    expect(struck).toEqual([
      "step 1 Read or create the issue skipped",
      "step 4 Claim on the board skipped",
      "step 4b Design proposals skipped",
      "step 5 Plan skipped",
      "step 10 Manual QA skipped",
      "step 14 After the merge skipped",
    ]);
    // Board 5.8's rows that run: Rate and ask, the workspace, Implement, Checks, Review, the PR, Follow, Merge, Clean up.
    expect(marks.filter((each) => each.querySelector("[data-shape=strike]") === null).map((each) => each.getAttribute("aria-label")?.split(" ")[1])).toEqual([
      "2",
      "3",
      "6",
      "7",
      "8",
      "9",
      "11",
      "12",
      "13",
      "15",
    ]);
  });
});

/** The golden Quick task strip at Implement (`fixtures/strip-quick-task.json`), with the current step's facts the golden leaves out. */
function quickTaskStrip(): StepStrip {
  return {
    marks: quickTaskGolden.marks as StepStrip["marks"],
    current: { step: "implement", agent: "gh-101", model: "sonnet", machine: "WSL Ubuntu", since: wakeAt(-60_000) },
  };
}

// Board 5.14's "Before the start": Change flow opens the flow chip with ▾ of boards 4.1 and 4.4 (D23), only before the start.
describe("Change flow", () => {
  const waiting: Item = { ...item, class: "todo", worker: null, pr: null, next: "", tier: "c2/high" };

  test("change_flow_shows_before_the_start_only", async () => {
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-101": waiting } }) });
    const shown = await panel("Feature");
    await userEvent.click(within(shown).getByRole("button", { name: "Change flow" }));
    const chip = within(shown).getByRole("combobox", { name: "Flow for #101" }) as HTMLSelectElement;
    expect([...chip.options].map((option) => option.textContent)).toEqual(["Feature", "Quick fix", "Quick task", "Research", "Brainstorm"]);
    expect(chip.value).toBe("feature");
    await userEvent.selectOptions(chip, "quick-fix");

    await waitFor(() => expect(written(app).filter((doc) => doc.kind === "command")).toEqual([expect.objectContaining({ kind: "command", type: "changeFlow", item: "acme-demo-101", flow: "quick-fix" })]));
    // The fake engine took it: the rating line names the user's flow, no longer a proposal (M-4).
    await waitFor(() => expect(shown.querySelector("[data-part=rating-line]")?.textContent).toContain("flow Quick fix · "));
    // The other half: once the Item started, Change flow goes (M-6).
    act(() => app.transport.apply({ items: { "acme-demo-101": { worker: { state: "working", port: 3101 } } } }));
    await waitFor(() => expect(within(shown).queryByRole("button", { name: "Change flow" })).toBeNull());
  });

  test("an Item that started has no Change flow; a blocked one that did not start has it (M-2)", async () => {
    const pr = { number: 7, review: null, gates: ["na", "na", "na", "na"] };
    for (const started of [{ ...waiting, worker: { state: "working", port: 3101 } }, { ...waiting, step: "plan" }, { ...waiting, class: "in-review", pr }, { ...waiting, class: "done" }] as Item[]) {
      unmountAll();
      mountApp({ fixture: seeded({ items: { "acme-demo-101": started } }) });
      const shown = await panel("Feature");
      expect(within(shown).queryByRole("button", { name: "Change flow" })).toBeNull();
    }
    unmountAll();
    mountApp({ fixture: seeded({ items: { "acme-demo-101": { ...waiting, class: "blocked", next: "blocked by the board" } } }) });
    const shown = await panel("Feature");
    expect(within(shown).getByRole("button", { name: "Change flow" })).toBeTruthy();
  });

  test("board 5.14's Before the start: Change flow and Skip; Skip sends the skip command", async () => {
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-101": waiting } }) });
    const shown = await panel("Feature");
    const before = shown.querySelector<HTMLElement>("[data-part=before-start]")!;
    expect(within(before).getAllByRole("button").map((button) => button.textContent)).toEqual(["Change flow", "Skip"]);
    await userEvent.click(within(before).getByRole("button", { name: "Skip" }));
    await waitFor(() => expect(written(app).filter((doc) => doc.kind === "command")).toEqual([expect.objectContaining({ type: "skip", item: "acme-demo-101" })]));
  });

  test("a refused Change flow says why under the chip, whatever the cell (M-2)", async () => {
    const AT = "2026-10-30T09:00:00.000Z";
    const refused = { id: "1-command-a", kind: "command", type: "changeFlow", item: "acme-demo-101", flow: "research", at: AT, doneAt: AT, note: "the flow is fixed once the Item started" } as unknown as InboxEntry;
    mountApp({ fixture: seeded({ items: { "acme-demo-101": waiting }, inbox: [refused] }) });
    const shown = await panel("Feature");
    expect(shown.querySelector("[data-part=change-flow-note]")?.textContent).toBe("the flow is fixed once the Item started");
  });

  test("an Item on a deleted user flow reads deleted flow in its strip (M-5)", async () => {
    const strip: StepStrip = { marks: [{ key: "implement", number: "7", mark: "current" }], current: { step: "implement", agent: "gh-101", model: "sonnet", machine: "WSL Ubuntu", since: wakeAt(-60_000) } };
    mountApp({ fixture: seeded({ items: { "acme-demo-101": { ...waiting, worker: { state: "working", port: 3101 }, flow: "f9" } }, strips: { "acme-demo-101": strip } }) });
    const shown = await panel("Feature");
    expect(within(shown).getByRole("group", { name: "Step strip" }).textContent).toContain("Step strip · flow deleted flow");
  });
});

// Board 6.6 (user-flow P3 Task 17, spec §5.5): an Item whose agent works offers "Stop the agent", an action that acts at
// once; the engine stops the agent and blocks the Item "stopped by you", with Retry (P3 Task 5).
describe("Stop the agent", () => {
  const working: Item = { ...item, class: "todo", pr: null, worker: { state: "working", port: null, host: "This machine" } };

  test("stop_the_agent_sends_stop_agent", async () => {
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-101": working } }) });
    const shown = await panel("Feature");

    const stop = within(shown).getByRole("button", { name: "Stop the agent" });
    expect(stop.dataset).toMatchObject({ action: "command", type: "stopAgent", item: "acme-demo-101" });
    // Board 6.6's line comes with the pause (the next test); board 5.14 draws none.
    expect(shown.querySelector("[data-part=stop-note]")).toBeNull();
    // Red: the danger look, as board 6.6's `.btn.red`.
    expect(getComputedStyle(stop).color).toBe("rgb(255, 90, 102)");
    await userEvent.click(stop);

    await waitFor(() => expect(written(app).map((doc) => (doc.kind === "command" ? [doc.type, doc.item] : [doc.kind]))).toEqual([["stopAgent", "acme-demo-101"]]));
    // The agent stopped: the Item is blocked "stopped by you" (the engine's words), with Retry, and Stop the agent is gone.
    await waitFor(() => expect(within(shown).getByRole("button", { name: "Retry" })).toBeTruthy());
    expect(shown.textContent).toContain("stopped by you");
    expect(within(shown).queryByRole("button", { name: "Stop the agent" })).toBeNull();
  });

  // Board 5.14 (Ruling R29): a working agent's four commands in one row: Message the agent (plain), Retry and Skip (dim),
  // Stop the agent (red), compact so the row stays one line at 1280 wide. The engine takes Retry (an escalation, a fresh
  // session one step up) and Skip (it stops the agent) on a working Item.
  test("a working agent's panel has the four commands of board 5.14, in one row", async () => {
    await page.viewport(1280, 800);
    try {
      mountApp({ fixture: seeded({ items: { "acme-demo-101": working } }) });
      const shown = await panel("Feature");
      const row = shown.querySelector<HTMLElement>("[data-part=item-commands]")!;
      const buttons = [...row.querySelectorAll("button")];
      expect(buttons.map((button) => button.textContent)).toEqual(["Message the agent", "Retry", "Skip", "Stop the agent"]);
      expect(new Set(buttons.map((button) => Math.round(button.getBoundingClientRect().top))).size, "one line at 1280").toBe(1);
      // Dim, as the board's `.btn.dim`: its words muted while the pointer is elsewhere.
      await userEvent.hover(shown.querySelector("h2")!);
      expect(getComputedStyle(within(row).getByRole("button", { name: "Retry" })).color).toBe("rgb(143, 166, 186)");
    } finally {
      await page.viewport(1440, 900);
    }
  });

  test("while paused a working agent's panel says how to stop one agent now (board 6.6)", async () => {
    mountApp({ fixture: seeded({ items: { "acme-demo-101": working }, paused: { at: new Date(FIXED_NOW).toISOString() } }) });
    const shown = await panel("Feature");
    expect(shown.querySelector("[data-part=stop-note]")?.textContent).toBe("To stop one agent now: Stop the agent, here in the Item panel.");
  });

  test("an Item with no working agent has no Stop the agent", async () => {
    mountApp({ fixture: seeded({ items: { "acme-demo-101": { ...working, worker: null } } }) });
    const shown = await panel("Feature");
    expect(within(shown).queryByRole("button", { name: "Stop the agent" })).toBeNull();
  });

  // Issue #132: a `done` Worker (its turn ended) leaves its session idle and alive while its PR waits on others: the
  // panel offers the same command, with no Retry or Skip beside it, and the Item stays as it is.
  test("an Item whose agent finished its turn but whose PR waits offers Stop the agent alone", async () => {
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-101": { ...working, worker: { state: "done", port: null, host: "This machine" } } } }) });
    const shown = await panel("Feature");

    const row = shown.querySelector<HTMLElement>("[data-part=item-commands]")!;
    expect([...row.querySelectorAll("button")].map((button) => button.textContent)).toEqual(["Stop the agent"]);
    await userEvent.click(within(row).getByRole("button", { name: "Stop the agent" }));
    await waitFor(() => expect(written(app).map((doc) => (doc.kind === "command" ? [doc.type, doc.item] : [doc.kind]))).toEqual([["stopAgent", "acme-demo-101"]]));
  });

  test("a merged Item offers no Stop the agent: its merge stopped the session", async () => {
    mountApp({ fixture: seeded({ items: { "acme-demo-101": { ...working, class: "done", worker: { state: "done", port: null, host: "This machine" } } } }) });
    const shown = await panel("Feature");
    expect(within(shown).queryByRole("button", { name: "Stop the agent" })).toBeNull();
  });

  test("a remote tab may stop an agent (§5.7)", async () => {
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-101": working } }), role: "remote" });
    const shown = await panel("Feature");
    await userEvent.click(within(shown).getByRole("button", { name: "Stop the agent" }));
    await waitFor(() => expect(written(app).map((doc) => (doc.kind === "command" ? doc.type : doc.kind))).toEqual(["stopAgent"]));
  });
});

// D17 U1 A (board 7.6): on a phone, Needs you and the open card come first; the reactor and the Item panel follow the
// queue, so the first card is in reach without a scroll past them.
test("on a phone the open card comes before the reactor and the Item panel", async () => {
  await atWindow(PHONE_WINDOW, async () => {
    mountApp({ fixture: SEED });
    const shown = await panel("Feature");
    const card = await screen.findByTestId("question-acme-demo-101-1");
    const reactor = document.querySelector<HTMLElement>(".reactor")!;
    const top = (element: Element) => element.getBoundingClientRect().top;
    expect(top(card)).toBeLessThan(top(reactor));
    expect(top(card)).toBeLessThan(top(shown));
    // The hive's head comes after the queue, as board 7.6 draws it.
    expect(top(card)).toBeLessThan(top(screen.getByTestId("hive")));
  });
});

// The Review desk Task 19b, board R.8: the panel of a taken-over PR.
describe("a taken-over PR", () => {
  const taken: Item = {
    ...item,
    n: 482,
    repo: "acme/api",
    title: "Bump spring-boot from 3.4 to 3.5",
    class: "in-review",
    requestedReview: {
      author: "dependabot[bot]",
      authorIsBot: true,
      createdAt: "2026-10-30T08:00:00.000Z",
      head: "a".repeat(40),
      base: "main",
      draft: false,
      takenOver: { at: "2026-10-30T08:40:00.000Z", head: "a".repeat(40) },
    },
  };

  test("the item panel warns about dependabot recreate", async () => {
    mountApp({ fixture: seedWith({ items: { "acme-api-482": taken } }) });
    await panel("Feature");
    select("acme-api-482");
    await waitFor(() => expect(tldr().textContent).toContain("Bump spring-boot from 3.4 to 3.5"));
    const warning = tldr().querySelector<HTMLElement>("[data-part=recreate-warning]")!;
    expect(warning.textContent).toBe("@dependabot recreate would overwrite the fix. Jarvis never sends it on a taken-over PR.");
    expect(within(warning).getByText("@dependabot recreate").tagName).toBe("CODE");
    // Board R.8's banner leads with the warning triangle.
    expect(warning.querySelector("svg")).not.toBeNull();
    // Its `n` is the PR's number: no issue chip from it (review fix I4).
    expect(within(tldr()).queryByRole("link", { name: /^Issue/ })).toBeNull();
    expect(tldr().textContent).toContain("The item stays in the Reviews batch. It ends with a MERGE? card, never by the bot merge rule.");
    // Board R.4's NO SKIP: a taken-over PR is followed up to its MERGE? card.
    expect(within(tldr()).queryByRole("button", { name: /^Skip/ })).toBeNull();
  });
});
