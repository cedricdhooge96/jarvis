import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { page, userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import inboxRequestJson from "../../../fixtures/samples/inbox-request.json";
import mergeChoiceJson from "../../../fixtures/samples/question-choice-merge.json";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Item } from "../protocol/generated/Item";
import type { ItemId } from "../protocol/generated/ItemId";
import type { Question } from "../protocol/generated/Question";
import { loadFixture } from "../transport/fixture";
import { LOCAL_HOST } from "../transport/localHost";
import "../index.css";
import { atWindow, DESKTOP_WINDOW, item, mountApp, nextFrames, PHONE_WINDOW, SAMPLES, seeded, unmountAll, wakeAt } from "./test-support";

afterEach(unmountAll);

/** The base store: item 101 with its open choice question. */
const SEED = seeded({ items: { "acme-demo-101": item() }, questions: { "acme-demo-101-1": SAMPLES.choice } });

/** The hex cell wrapper of an Item: the element that carries the slot, the ring and the motion classes. */
function cellOf(id: string): HTMLElement {
  const cell = screen.getByTestId(`hex-${id}`).parentElement;
  if (!cell) {
    throw new Error(`no cell around hex-${id}`);
  }
  return cell;
}

/** The ids of the hive's hexes, in document order. */
function hexOrder(): string[] {
  return [...screen.getByTestId("hive").querySelectorAll<HTMLElement>("[data-testid^='hex-']")].map(
    (hex) => hex.dataset["testid"] ?? "",
  );
}

/** The hive's cells that carry the one-shot flip. */
function flipping(): Element[] {
  return [...screen.getByTestId("hive").querySelectorAll(".cell.flip")];
}

test("Hive renders one cell per item with data-testid", async () => {
  mountApp();
  await screen.findByTestId("hex-acme-demo-101");
  const ids = Object.keys(loadFixture("working").hud.items);
  for (const id of ids) {
    expect(screen.getByTestId(`hex-${id}`).dataset["item"]).toBe(id);
  }
  const hive = screen.getByTestId("hive");
  const itemCells = [...hive.querySelectorAll('[data-action="select"]')].filter((cell) =>
    ids.includes(cell.getAttribute("data-item") ?? ""),
  );
  expect(itemCells).toHaveLength(ids.length);
  expect(hive.querySelector('[data-testid="hex-add"]')).toBeTruthy();
  expect(hive.querySelector('[data-testid="hex-fold-merged"]')?.textContent).toContain("×3");
});

test("Hive names the add tile by the glossary's word", async () => {
  mountApp();
  expect(await screen.findByRole("button", { name: "Add a request for Jarvis" })).toBe(screen.getByTestId("hex-add"));
});

test("Hive places each cell at its captured slot", async () => {
  mountApp();
  const cell = (await screen.findByTestId("hex-acme-demo-105")).parentElement;
  expect(cell?.style.getPropertyValue("--x")).toBe("113px");
  expect(cell?.style.getPropertyValue("--y")).toBe("195px");
  expect(cell?.style.getPropertyValue("--px")).toBe("84px");
});

test("Hive keeps cell DOM nodes across a snapshot", async () => {
  const app = mountApp();
  const before = await screen.findByTestId("hex-acme-demo-102");
  const flipped = screen.getByTestId("hex-acme-demo-110");
  app.transport.apply({ items: { "acme-demo-110": { class: "done", pr: null } } });
  await waitFor(() => expect(screen.getByTestId("hex-acme-demo-110").textContent).toContain("MERGED"));
  expect(screen.getByTestId("hex-acme-demo-102")).toBe(before);
  expect(screen.getByTestId("hex-acme-demo-110")).toBe(flipped);
  await waitFor(() => expect(flipped.parentElement?.classList.contains("flip")).toBe(true));
});

describe("hive order", () => {
  test("puts the most actionable cell first and keeps the selection", async () => {
    const app = mountApp({
      fixture: seeded({
        items: {
          "acme-demo-100": item({ n: 100, class: "done", worker: null }),
          "acme-demo-101": item(),
        },
      }),
    });
    fireEvent.click(await screen.findByTestId("hex-acme-demo-100"));
    act(() => app.transport.apply({ items: { "acme-demo-101": { class: "skipped", worker: null } } }));

    await waitFor(() => expect(hexOrder().indexOf("hex-acme-demo-101")).toBeLessThan(hexOrder().indexOf("hex-acme-demo-100")));
    expect(screen.getByTestId("hex-acme-demo-100").getAttribute("aria-pressed")).toBe("true");
    expect(cellOf("acme-demo-101").style.getPropertyValue("--x")).toBe("113px");
    expect(cellOf("acme-demo-101").style.getPropertyValue("--y")).toBe("65px");
  });

  test("a cell names its word on its root and wears its state's class; a QA plan's cell reads QA in its own ring", async () => {
    mountApp({
      fixture: seeded({
        items: { "acme-demo-101": item(), "acme-demo-102": item({ n: 102, worker: { state: "blocked", port: 3102 } }) },
        questions: { "acme-demo-102-1": { ...SAMPLES.qa, item: "acme-demo-102" } as Question },
      }),
    });
    await screen.findByTestId("hex-acme-demo-102");
    const data = (id: string) => [cellOf(id).dataset["word"], cellOf(id).dataset["sub"], cellOf(id).dataset["group"]];
    expect(data("acme-demo-101")).toEqual(["WORKING", "FIXING", "working"]);
    expect(data("acme-demo-102")).toEqual(["QA", undefined, "needs-you"]);
    expect(cellOf("acme-demo-102").classList.contains("cell-qa")).toBe(true);
    expect(cellOf("acme-demo-102").classList.contains("cell-blocked")).toBe(false);
  });

  // Board 4.5, Ruling R48: the engine's rating in flight is the cell's RATING…; the answer that lands takes it away.
  test("a todo cell whose rating runs says TODO · RATING…, and loses it when the rating lands", async () => {
    const unrated = item({ n: 102, class: "todo", worker: null, pr: null });
    delete unrated.tier;
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-102": unrated }, ratingsInFlight: ["acme-demo-102"] }) });
    await screen.findByTestId("hex-acme-demo-102");
    expect([cellOf("acme-demo-102").dataset["word"], cellOf("acme-demo-102").dataset["sub"]]).toEqual(["TODO", "RATING…"]);
    act(() => app.transport.setRatingsInFlight([]));
    await waitFor(() => expect(cellOf("acme-demo-102").dataset["sub"]).toBeUndefined());
  });

  test("marks a cell a worker is on as working, and no other", async () => {
    mountApp({
      fixture: seeded({ items: { "acme-demo-101": item(), "acme-demo-102": item({ n: 102, worker: null }) } }),
    });
    await screen.findByTestId("hex-acme-demo-101");
    expect(cellOf("acme-demo-101").classList.contains("cell-working")).toBe(true);
    expect(cellOf("acme-demo-102").classList.contains("cell-working")).toBe(false);
  });

  test("fills the hive row by row from the top left", async () => {
    mountApp({
      fixture: seeded({
        items: {
          "acme-demo-100": item({ n: 100, class: "done", worker: null }),
          "acme-demo-101": item(),
          "acme-demo-102": item({ n: 102, class: "skipped", worker: null }),
          "acme-demo-103": item({ n: 103, worker: { state: "blocked", port: null } }),
        },
      }),
    });
    await screen.findByTestId("hex-acme-demo-103");
    const slot = (id: string) =>
      ["--x", "--y", "--px", "--py"].map((name) => cellOf(id).style.getPropertyValue(name)).join(" ");
    expect(slot("acme-demo-103")).toBe("113px 65px 84px 48px");
    expect(slot("acme-demo-101")).toBe("226px 0px 168px 0px");
    expect(slot("acme-demo-102")).toBe("0px 130px 0px 97px");
    expect(slot("acme-demo-100").startsWith("113px 195px")).toBe(true);
    expect(screen.getByTestId("hex-fold-merged")).toBeTruthy();
  });

  test("folds todo before merged on the phone", async () => {
    mountApp({
      fixture: seeded({
        items: {
          "acme-demo-100": item({ n: 100, class: "done", worker: null }),
          "acme-demo-102": item({ n: 102, class: "todo", worker: null, pr: null }),
        },
      }),
    });
    await screen.findByTestId("hex-fold-merged");
    expect(hexOrder().indexOf("hex-fold-todo")).toBeLessThan(hexOrder().indexOf("hex-fold-merged"));
  });

  test("on a phone a tap on a hex brings its Item's panel, after the queue and above the board, into view", async () => {
    const size = [window.innerWidth, window.innerHeight] as const;
    try {
      await page.viewport(390, 844);
      mountApp();
      // From 105 to 101, whose five cards keep the page as tall: only a scroll brings the panel up.
      await userEvent.click(await screen.findByTestId("hex-acme-demo-105"));
      const hex = screen.getByTestId("hex-acme-demo-101");
      const panel = document.querySelector<HTMLElement>("[data-part=tldr]");
      // Board 7.6 (D17 U1 A): the panel follows the queue, so at the page's top it is below the fold.
      window.scrollTo(0, 0);
      expect(panel?.getBoundingClientRect().top).toBeGreaterThan(window.innerHeight);
      expect(panel!.getBoundingClientRect().bottom).toBeLessThanOrEqual(screen.getByTestId("hive").getBoundingClientRect().top);
      await userEvent.click(hex);
      await nextFrames();
      const top = panel?.getBoundingClientRect().top ?? Number.NaN;
      // Scrolled to its start: a half pixel of the page's fractional layout may sit above the edge.
      expect(top).toBeGreaterThanOrEqual(-1);
      expect(top).toBeLessThan(window.innerHeight);
      expect(panel?.textContent).toContain("Add the export button");
      // The focus goes with the eye: to the panel, the focus home, without a second scroll.
      expect(document.activeElement).toBe(panel?.querySelector("[data-focus-home]"));
    } finally {
      await page.viewport(...size);
    }
  });

  // Parity fix 1 and 2: board 0.1 draws a TODO cell with no ring and a MERGED cell with one thin ring, so the open
  // fold outlines its own cell only, never the cells it shows.
  test("an open fold outlines its own cell only, on the phone only: the cells it shows keep their state's ring", async () => {
    mountApp({
      fixture: seeded({
        items: {
          "acme-demo-100": item({ n: 100, class: "done", worker: null }),
          "acme-demo-102": item({ n: 102, class: "todo", worker: null, pr: null }),
        },
      }),
    });
    const outline = (cell: HTMLElement) => getComputedStyle(cell.querySelector(".cell-outline")!).stroke;
    const foldCell = (word: string) => screen.getByTestId(`hex-fold-${word}`).parentElement!;
    await screen.findByTestId("hex-fold-todo");
    await atWindow(PHONE_WINDOW, async () => {
      await userEvent.click(screen.getByTestId("hex-fold-todo"));
      await userEvent.click(screen.getByTestId("hex-fold-merged"));
      await expect.poll(() => outline(foldCell("todo"))).not.toBe("rgba(0, 0, 0, 0)");
      await expect.poll(() => outline(foldCell("merged"))).not.toBe("rgba(0, 0, 0, 0)");
      expect(cellOf("acme-demo-102").className).not.toContain("in-fold");
      expect(cellOf("acme-demo-100").className).not.toContain("in-fold");
      // (#102, the first Item, is the selected one, so its outline is the selection's.)
      expect(outline(cellOf("acme-demo-100"))).toBe("rgba(0, 0, 0, 0)");
    });
    // A desktop has no folds. (The outline's colour eases over 160ms when the window changes.)
    await atWindow(DESKTOP_WINDOW, () => expect.poll(() => outline(cellOf("acme-demo-100"))).toBe("rgba(0, 0, 0, 0)"));
  });

  test("on a phone an open fold's cells follow it in the tab order", async () => {
    await atWindow(PHONE_WINDOW, async () => {
      mountApp({
        fixture: seeded({
          items: {
            "acme-demo-100": item({ n: 100, class: "done", worker: null }),
            "acme-demo-101": item(),
            "acme-demo-102": item({ n: 102, class: "todo", worker: null, pr: null }),
          },
        }),
      });
      const fold = await screen.findByTestId("hex-fold-todo");
      await userEvent.click(fold);
      expect(fold.getAttribute("aria-expanded")).toBe("true");
      fold.focus();
      await userEvent.tab();
      expect(document.activeElement).toBe(screen.getByTestId("hex-acme-demo-102"));
      await userEvent.tab();
      expect(document.activeElement).toBe(screen.getByTestId("hex-fold-merged"));
    });
  });

  test("a phone fold is a toggle: a tap opens it and its cells follow it, a second tap shuts it", async () => {
    mountApp({
      fixture: seeded({
        items: {
          "acme-demo-100": item({ n: 100, class: "done", worker: null }),
          "acme-demo-102": item({ n: 102, class: "todo", worker: null, pr: null }),
        },
      }),
    });
    const fold = await screen.findByRole("button", { name: "TODO, 1 item" });
    expect(fold).toBe(screen.getByTestId("hex-fold-todo"));
    expect(fold.getAttribute("aria-expanded")).toBe("false");
    expect(cellOf("acme-demo-102").style.getPropertyValue("--px")).toBe("");

    await userEvent.click(fold);
    expect(fold.getAttribute("aria-expanded")).toBe("true");
    // The add tile, the TODO fold, then its cell.
    expect(cellOf("acme-demo-102").style.getPropertyValue("--px")).toBe("168px");
    expect(screen.getByTestId("hex-fold-merged").getAttribute("aria-expanded")).toBe("false");

    await userEvent.click(fold);
    expect(fold.getAttribute("aria-expanded")).toBe("false");
    expect(cellOf("acme-demo-102").style.getPropertyValue("--px")).toBe("");
  });
});

// Issue #63, the "Flower" (board P5-Flower): an umbrella's epic is a cell at the heart of its children, on one ground.
describe("an epic in the hive is a flower", () => {
  const child = (n: number, fields: Partial<Item> = {}) => item({ n, title: `Part ${n}`, class: "todo", worker: null, pr: null, parent: "acme-demo-40" as ItemId, ...fields });
  const TERRITORY = seeded({
    items: {
      "acme-demo-12": item({ n: 12, title: "Loose work", class: "todo", worker: null, pr: null }),
      "acme-demo-40": item({ n: 40, title: "Checkout redesign", class: "umbrella", worker: null, pr: null }),
      "acme-demo-41": child(41, { class: "done" }),
      "acme-demo-42": child(42),
      "acme-demo-44": child(44),
    },
    questions: { "acme-demo-44-1": { ...SAMPLES.choice, item: "acme-demo-44" as ItemId } },
  });
  const NAME = "Epic #40, 1 of 3 closed, acme-demo-40, Checkout redesign";

  /** A cell's lattice place, from its placement: [column step, half rows] on a desktop. */
  const placeOf = (id: string) => {
    const cell = cellOf(id);
    return { x: parseFloat(cell.style.getPropertyValue("--x")), y: parseFloat(cell.style.getPropertyValue("--y")) };
  };

  test("the epic is a cell, its hex like any other: before its children, at its asking child's place, all on one ground; no tab", async () => {
    await atWindow(DESKTOP_WINDOW, async () => {
      mountApp({ fixture: TERRITORY });
      const epic = await screen.findByRole("button", { name: NAME });
      expect(epic).toBe(screen.getByTestId("hex-acme-demo-40"));
      expect(screen.queryByTestId("tab-acme-demo-40")).toBeNull();
      expect(epic.textContent).toContain("EPIC · #40");
      expect(epic.textContent).toContain("Checkout redesign");
      expect(epic.textContent).toContain("1/3 CLOSED");
      // The asking child ranks first, so the cluster does: its epic, then its children in their own order.
      expect(hexOrder().filter((id) => id.startsWith("hex-acme"))).toEqual(["hex-acme-demo-40", "hex-acme-demo-44", "hex-acme-demo-42", "hex-acme-demo-41", "hex-acme-demo-12"]);
      for (const id of ["acme-demo-40", "acme-demo-44", "acme-demo-42", "acme-demo-41"]) {
        expect(cellOf(id).classList.contains("on-ground"), id).toBe(true);
      }
      expect(cellOf("acme-demo-40").classList.contains("cell-epic")).toBe(true);
      expect(cellOf("acme-demo-12").classList.contains("on-ground")).toBe(false);
      // Each child touches the epic on the lattice: one row above or below, or one column aside and half a row off.
      const heart = placeOf("acme-demo-40");
      for (const id of ["acme-demo-44", "acme-demo-42", "acme-demo-41"]) {
        const { x, y } = placeOf(id);
        const [dx, dy] = [Math.abs(x - heart.x), Math.abs(y - heart.y)];
        expect((dx === 0 && dy === 130) || (dx === 113 && dy === 65), `${id} next to the epic`).toBe(true);
      }
      expect(screen.getByTestId("hive").querySelectorAll("svg[data-part=ground-wide] polygon[data-part=tile]")).toHaveLength(4);
      expect(document.querySelector("[data-part=hive-label] p")?.textContent).toBe("Hive · 4 items · 1 epic");
      expect(screen.getByTestId("territory-counts-#40")).toHaveTextContent("#40 · 1 of 3 merged · 1 asks you · 1 task open");
    });
  });

  test("a press on the epic cell opens the epic's panel and the cell wears the selection; a child keeps its own", async () => {
    await atWindow(DESKTOP_WINDOW, async () => {
      mountApp({ fixture: TERRITORY });
      const epic = await screen.findByRole("button", { name: NAME });
      expect(epic.getAttribute("aria-pressed")).toBe("false");
      await userEvent.click(epic);
      await waitFor(() => expect(epic.getAttribute("aria-pressed")).toBe("true"));
      expect(cellOf("acme-demo-40").classList.contains("is-selected")).toBe(true);
      expect(document.querySelector("[data-part=tldr]")?.textContent).toContain("Checkout redesign");
      await userEvent.click(screen.getByTestId("hex-acme-demo-42"));
      await waitFor(() => expect(cellOf("acme-demo-42").classList.contains("is-selected")).toBe(true));
      expect(epic.getAttribute("aria-pressed")).toBe("false");
    });
  });

  test("on a phone the same flower: the epic cell at its children's heart, no fold; its children never fold into MERGED", async () => {
    await atWindow(PHONE_WINDOW, async () => {
      mountApp({ fixture: TERRITORY });
      const epic = await screen.findByRole("button", { name: NAME });
      expect(epic.getAttribute("aria-expanded")).toBeNull();
      expect(epic.textContent).toContain("EPIC");
      expect(screen.queryByTestId("hex-fold-merged")).toBeNull();
      for (const id of ["acme-demo-40", "acme-demo-44", "acme-demo-42", "acme-demo-41"]) {
        expect(cellOf(id).style.getPropertyValue("--px"), id).not.toBe("");
      }
      // The page follows the screen: the epic, then its children.
      epic.focus();
      await userEvent.tab();
      expect(document.activeElement).toBe(screen.getByTestId("hex-acme-demo-44"));
      expect(screen.getByTestId("hive").querySelectorAll("svg[data-part=ground-narrow] polygon[data-part=tile]")).toHaveLength(4);
    });
  });

  test("an umbrella with no child in view keeps its own cell", async () => {
    mountApp({ fixture: seeded({ items: { "acme-demo-40": item({ n: 40, class: "umbrella", worker: null, pr: null }), "acme-demo-12": item({ n: 12, worker: null, pr: null }) } }) });
    expect((await screen.findByTestId("hex-acme-demo-40")).textContent).toContain("UMBRELLA");
    expect(cellOf("acme-demo-40").classList.contains("cell-epic")).toBe(false);
  });
});

describe("hive", () => {
  test("counts one item in the singular", async () => {
    mountApp({ fixture: SEED });
    const label = await screen.findByText(/^Hive/);
    expect(label.textContent).toBe("Hive · 1 item");
  });

  test("counts more items in the plural", async () => {
    mountApp({
      fixture: seeded({
        items: { "acme-demo-101": item(), "acme-demo-102": item({ n: 102 }) },
        questions: { "acme-demo-101-1": SAMPLES.choice },
      }),
    });
    const label = await screen.findByText(/^Hive/);
    expect(label.textContent).toBe("Hive · 2 items");
  });

  test("sizes the phone hive to the cells it shows", async () => {
    mountApp({ fixture: SEED });
    const field = (await screen.findByTestId("hex-add")).closest<HTMLElement>(".hive-field");
    expect(field?.style.getPropertyValue("--phone-width")).toBe("196px");
    expect(field?.style.getPropertyValue("--phone-height")).toBe("145px");
  });
});

describe("motion", () => {
  test("keeps a question cell still when only its item changed", async () => {
    const app = mountApp({ fixture: SEED });
    await screen.findByTestId("hex-acme-demo-101");
    act(() => app.transport.apply({ items: { "acme-demo-101": { worker: null, class: "done" } } }));
    await waitFor(() => expect(app.store.getSnapshot().snapshot?.state.items["acme-demo-101"]?.class).toBe("done"));
    await nextFrames();
    expect(flipping()).toEqual([]);
  });

  test("flips a cell whose state changed, once", async () => {
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-101": item() } }) });
    await screen.findByTestId("hex-acme-demo-101");
    expect(flipping()).toEqual([]);

    act(() => app.transport.apply({ items: { "acme-demo-101": { worker: null, class: "done" } } }));
    await waitFor(() => expect(cellOf("acme-demo-101").classList.contains("flip")).toBe(true));
    await expect.poll(flipping).toEqual([]);
    act(() => app.transport.apply({ run: { iteration: 4 } }));
    await waitFor(() => expect(flipping()).toEqual([]));
  });

  test("keeps the flip through a sibling snapshot", async () => {
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-101": item() } }) });
    await screen.findByTestId("hex-acme-demo-101");

    act(() => {
      app.transport.apply({ items: { "acme-demo-101": { worker: null, class: "done" } } });
      app.transport.apply({ repos: { "acme/api": { state: "confirmed", proposal: null, connectedAt: "2026-10-28T09:00:00Z" } } });
    });
    await waitFor(() => expect(cellOf("acme-demo-101").classList.contains("flip")).toBe(true));
    expect(document.querySelector("[data-part=repos]")?.textContent).toBe("acme/api");
  });

  test("flips a cell when its question opens", async () => {
    const app = mountApp({
      fixture: seeded({
        items: { "acme-demo-101": item() },
        questions: { "acme-demo-101-0": SAMPLES.choice },
        inbox: [
          {
            id: "1793173040000-answer-a0",
            kind: "answer",
            question: "acme-demo-101-0",
            questionAskedAt: SAMPLES.choice.askedAt,
            answer: "Above the table, right-aligned",
            attachments: [],
            at: "2026-10-28T09:34:00Z",
            doneAt: null,
            note: null,
          },
        ],
      }),
    });
    await screen.findByTestId("hex-acme-demo-101");
    expect(cellOf("acme-demo-101").classList.contains("cell-question")).toBe(false);

    act(() => app.transport.apply({ questions: { "acme-demo-101-1": { ...SAMPLES.choice, askedAt: wakeAt(0) } } }));
    await waitFor(() => expect(cellOf("acme-demo-101").classList.contains("flip")).toBe(true));
    expect(cellOf("acme-demo-101").classList.contains("cell-question")).toBe(true);
  });

  test("does not flip the question cell on the first snapshot", async () => {
    mountApp({ fixture: SEED });
    await screen.findByTestId("hex-acme-demo-101");
    expect(flipping()).toEqual([]);
  });
});

describe("add tile look", () => {
  test("draws the add tile as an action: a dashed hex outline and a plus above ADD", async () => {
    mountApp({ fixture: SEED });
    const add = await screen.findByTestId("hex-add");
    const tile = add.parentElement;
    const plus = add.querySelector("svg[aria-hidden=true][viewBox='0 0 24 24'] path");
    expect(plus?.getAttribute("stroke-width")).toBe("1.5");
    expect(plus?.getAttribute("vector-effect")).toBe("non-scaling-stroke");
    expect(add.querySelector(".word")?.textContent).toBe("ADD");
    const outline = tile?.querySelector("svg.add-outline[viewBox='0 0 150 130'][preserveAspectRatio=none][aria-hidden=true] polygon");
    expect(outline?.getAttribute("stroke-dasharray")).toBe("6 4");
    // Enabled (Ruling 4d): it opens the add dialog.
    expect((add as HTMLButtonElement).disabled).toBe(false);
    await userEvent.click(add);
    expect(screen.getByRole("dialog", { name: "Add work" }).matches(":modal")).toBe(true);
  });
});

type RequestEntry = Extract<InboxEntry, { kind: "request" }>;

/** The sample request with this id and these fields over it. */
function requestDoc(id: string, fields: Partial<RequestEntry> = {}): InboxEntry {
  return { id, ...(inboxRequestJson as Omit<RequestEntry, "id">), ...fields };
}

describe("add tile", () => {
  const PENDING = requestDoc("1-request", { type: "text", text: "Fix the header on the run page please" });

  test("puts the add tile first and the items after it", async () => {
    mountApp({ fixture: SEED });
    const add = await screen.findByTestId("hex-add");

    expect(hexOrder()).toEqual(["hex-add", "hex-acme-demo-101"]);
    expect([add.parentElement?.style.getPropertyValue("--x"), add.parentElement?.style.getPropertyValue("--y")]).toEqual(["0px", "0px"]);
    expect([cellOf("acme-demo-101").style.getPropertyValue("--x"), cellOf("acme-demo-101").style.getPropertyValue("--y")]).toEqual(["113px", "65px"]);
    expect(add.dataset["action"]).toBe("open-add");
  });

  test("shows a pending request after the add tile and hides an accepted one", async () => {
    const accepted = { ...PENDING, id: "2-request", text: "Accepted request", doneAt: wakeAt(0), item: "acme-demo-req-1" } as InboxEntry;
    mountApp({ fixture: seeded({ items: { "acme-demo-101": item() }, questions: { "acme-demo-101-1": SAMPLES.choice }, inbox: [PENDING, accepted] }) });
    const request = await screen.findByTestId("hex-request-1-request");

    expect(request.textContent).toContain("ADD · pending");
    expect(request.textContent).toMatch(/Requested \d\d:\d\d/);
    expect(screen.getByTestId("hive").textContent).not.toContain("Accepted request");
    expect(screen.queryByTestId("hex-request-2-request")).toBeNull();
    expect(hexOrder()).toEqual(["hex-add", "hex-request-1-request", "hex-acme-demo-101"]);
  });

  test("names a pending request PENDING on the phone", async () => {
    mountApp({ fixture: seeded({ items: { "acme-demo-101": item() }, questions: { "acme-demo-101-1": SAMPLES.choice }, inbox: [PENDING] }) });
    const word = (await screen.findByTestId("hex-request-1-request")).querySelector(".word")!;

    // A desktop-only part (`.wide-only`), then a phone-only one (`.narrow-only`).
    const [wide, narrow] = [...word.children] as HTMLElement[];
    expect([wide?.textContent, wide?.className]).toEqual(["ADD · pending", "max-wide:hidden"]);
    expect([narrow?.textContent, narrow?.className]).toEqual(["PENDING", "wide:hidden"]);
  });

  test("shows two request-born items of one repository as two cells", async () => {
    const requestItem = (n: string) => item({ n, type: "Request", source: "hud", class: "todo", worker: null, pr: null });
    mountApp({
      fixture: seeded({
        items: { "acme-demo-101": item(), "acme-demo-req-1": requestItem("req-1"), "acme-demo-req-2": requestItem("req-2") },
        questions: { "acme-demo-101-1": SAMPLES.choice },
      }),
    });
    await screen.findByTestId("hex-acme-demo-req-2");

    fireEvent.click(screen.getByTestId("hex-acme-demo-req-1"));

    expect(screen.getByTestId("hex-acme-demo-req-1").getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByTestId("hex-acme-demo-req-2").getAttribute("aria-pressed")).toBe("false");
    const title = document.querySelector("[data-part=tldr] h2");
    expect(title?.firstElementChild?.textContent).toBe("REQUEST");
  });
});

describe("permission card", () => {
  test("the cell of an item on a permission prompt says PERMISSION in its own ring, first in the hive", async () => {
    const permission = { ...SAMPLES.permission, item: "acme-demo-102", agent: "gh-101", askedAt: "2026-10-28T09:32:00Z" } as Question;
    mountApp({
      fixture: seeded({
        items: { "acme-demo-101": item(), "acme-demo-102": item({ n: 102, class: "todo", worker: null, pr: null }) },
        questions: { "acme-demo-102-5": permission },
      }),
    });
    await screen.findByTestId("hex-acme-demo-102");

    expect(hexOrder().indexOf("hex-acme-demo-102")).toBeLessThan(hexOrder().indexOf("hex-acme-demo-101"));
    const hex = screen.getByTestId("hex-acme-demo-102");
    expect(hex.getAttribute("aria-label")).toMatch(/^PERMISSION, acme-demo-102,/);
    expect(cellOf("acme-demo-102").classList).toContain("cell-permission");
    expect(getComputedStyle(hex.querySelector(".word")!).color).toBe("rgb(242, 184, 75)");
    const [wide, narrow] = [...hex.querySelectorAll(".word > span")];
    expect([wide?.textContent, narrow?.textContent]).toEqual(["PERMISSION", "ALLOW?"]);
  });
});

test("a cell's ring is the frame's polygon only: no utility's 1px ring shadow bleeds through its clipped edge", async () => {
  mountApp({ fixture: SEED });
  await screen.findByTestId("hex-acme-demo-101");

  // Tailwind's `ring` utility is a 1px currentColor box-shadow: on a `.ring` class it would draw a text-coloured
  // hairline on each hex's top and bottom rows. The ring is `.cell-ring`, a polygon of the frame.
  for (const part of [cellOf("acme-demo-101"), screen.getByTestId("hex-acme-demo-101")]) {
    expect(getComputedStyle(part).boxShadow).toBe("none");
  }
  expect(cellOf("acme-demo-101").querySelector("svg.cell-frame polygon.cell-ring")).not.toBeNull();
});

// Task 15: what each cell shows inside its hex (board 0.1, R13 to R15), and its accessible name (Review Focus 1).
describe("a cell's content", () => {
  /** The visible words of a cell at the window's size, in order. */
  function shownWords(id: string): string[] {
    const hex = screen.getByTestId(`hex-${id}`);
    return [...hex.querySelectorAll<HTMLElement>("*")]
      .filter((element) => element.children.length === 0 && element.textContent !== "" && element.checkVisibility())
      .map((element) => element.textContent ?? "");
  }

  test("a WORKING cell shows its sub-word on a desktop and on a phone (D3)", async () => {
    mountApp({ fixture: seeded({ items: { "acme-demo-101": item() } }) });
    await screen.findByTestId("hex-acme-demo-101");
    // The one cell is selected, so its last line says so; on a desktop its batch mark is under the number (D4).
    await atWindow(DESKTOP_WINDOW, () => expect.poll(() => shownWords("acme-demo-101")).toEqual(["WORKING", "FIXING", "101 · :3101", "IT", "selected"]));
    const sub = [...screen.getByTestId("hex-acme-demo-101").querySelectorAll("span")].find((span) => span.textContent === "FIXING")!;
    expect(getComputedStyle(sub).color).toBe("rgb(143, 166, 186)");
    await atWindow(PHONE_WINDOW, () => expect.poll(() => shownWords("acme-demo-101")).toEqual(["WORKING", "FIXING", "101", "selected"]));
  });

  test("MERGE? shows one question mark, the word's own, on a desktop and a phone, and its name says MERGE?", async () => {
    const merge = { ...mergeChoiceJson, item: "acme-demo-101" } as Question;
    mountApp({ fixture: seeded({ items: { "acme-demo-101": item({ worker: null }) }, questions: { "acme-demo-101-1": merge } }) });
    await screen.findByTestId("hex-acme-demo-101");
    await atWindow(DESKTOP_WINDOW, () => expect.poll(() => shownWords("acme-demo-101")[0]).toBe("MERGE?"));
    await atWindow(DESKTOP_WINDOW, () => expect.poll(() => shownWords("acme-demo-101")).not.toContain("?"));
    await atWindow(PHONE_WINDOW, () => expect.poll(() => shownWords("acme-demo-101")[0]).toBe("MERGE?"));
    await atWindow(PHONE_WINDOW, () => expect.poll(() => shownWords("acme-demo-101")).not.toContain("?"));
    expect(cellOf("acme-demo-101").dataset["sub"]).toBeUndefined();
    expect(screen.getByTestId("hex-acme-demo-101").getAttribute("aria-label")).toMatch(/^MERGE\?, /);
  });

  test("MACHINE DOWN reads on two lines on a desktop, DOWN on a phone", async () => {
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-101": item({ worker: { state: "working", port: 3101, host: "Build box" } }) } }) });
    await screen.findByTestId("hex-acme-demo-101");
    act(() => app.transport.setHosts([{ ...LOCAL_HOST, name: "Build box", state: { type: "unreachable", since: "2026-10-30T09:50:00.000Z", reason: "timed out" } }]));
    await waitFor(() => expect(cellOf("acme-demo-101").dataset["word"]).toBe("MACHINE DOWN"));
    await atWindow(DESKTOP_WINDOW, () => expect.poll(() => shownWords("acme-demo-101").slice(0, 2)).toEqual(["MACHINE", "DOWN"]));
    await atWindow(PHONE_WINDOW, () => expect.poll(() => shownWords("acme-demo-101")[0]).toBe("DOWN"));
  });

  test("a PR · CI cell shows the mini ring, a WAITING FOR cell its reviewer", async () => {
    mountApp({
      fixture: seeded({
        items: {
          "acme-demo-101": item({ worker: null, pr: { number: 120, review: "REVIEW_REQUIRED", gates: ["ok", "run", "wait", "ok"], wait: { owner: "ci", who: "CI", text: "checks run" } } }),
          "acme-demo-102": item({ n: 102, worker: null }),
        },
      }),
    });
    await screen.findByTestId("hex-acme-demo-102");
    await userEvent.click(screen.getByTestId("hex-acme-demo-102"));
    await atWindow(DESKTOP_WINDOW, async () => {
      expect(cellOf("acme-demo-101").dataset["word"]).toBe("PR · CI");
      expect(screen.getByTestId("hex-acme-demo-101").querySelector("svg.gate-ring[data-ring=mini]")).not.toBeNull();
      expect(cellOf("acme-demo-102").dataset["word"]).toBe("WAITING FOR");
      expect(screen.getByTestId("hex-acme-demo-102").querySelector("svg.gate-ring")).toBeNull();
      await expect.poll(() => shownWords("acme-demo-102").slice(0, 2)).toEqual(["WAITING FOR", "@reviewer-a"]);
    });
  });

  // Parity fix 11 (Ruling 2-R13): the selection is the outline; a selected PR · CI cell keeps its mini ring, its
  // shape, so its state is never its colour alone. Another selected cell still says "selected".
  test("a selected PR · CI cell keeps its mini ring and its outline, with no word in its place", async () => {
    mountApp({
      fixture: seeded({
        items: {
          "acme-demo-101": item({ worker: null, pr: { number: 120, review: "REVIEW_REQUIRED", gates: ["ok", "run", "wait", "ok"], wait: { owner: "ci", who: "CI", text: "checks run" } } }),
        },
      }),
    });
    await userEvent.click(await screen.findByTestId("hex-acme-demo-101"));
    await atWindow(DESKTOP_WINDOW, async () => {
      const hex = screen.getByTestId("hex-acme-demo-101");
      expect(hex.getAttribute("aria-pressed")).toBe("true");
      expect(cellOf("acme-demo-101").className).toContain("is-selected");
      await expect.poll(() => hex.querySelector<SVGElement>("svg.gate-ring[data-ring=mini]")?.checkVisibility() ?? false).toBe(true);
      expect(shownWords("acme-demo-101")).not.toContain("selected");
    });
  });

  // Review Focus 1 (fix round 1): on a phone a PR · CI cell keeps its shape, the arcs, under its word and number; a
  // cherry-pick's CP badge clears the word.
  test("on a phone a PR · CI cell shows its word, its number and the mini ring, and its CP badge clears the word", async () => {
    mountApp({
      fixture: seeded({
        items: {
          "acme-demo-101": item({ class: "cherry-pick", worker: null, pr: { number: 127, review: "REVIEW_REQUIRED", gates: ["ok", "run", "wait", "ok"], wait: { owner: "ci", who: "CI", text: "checks run" } } }),
          "acme-demo-102": item({ n: 102, worker: null }),
        },
      }),
    });
    await screen.findByTestId("hex-acme-demo-102");
    await userEvent.click(screen.getByTestId("hex-acme-demo-102"));
    await atWindow(PHONE_WINDOW, async () => {
      const hex = screen.getByTestId("hex-acme-demo-101");
      expect(cellOf("acme-demo-101").dataset["word"]).toBe("PR · CI");
      await expect.poll(() => hex.querySelector<SVGElement>("svg.gate-ring[data-ring=mini]")?.checkVisibility() ?? false).toBe(true);
      expect(shownWords("acme-demo-101").slice(0, 2)).toEqual(["PR · CI", "101"]);
      const word = hex.querySelector(".word > span:not(.max-wide\\:hidden)")!.getBoundingClientRect();
      const badge = [...hex.querySelectorAll("span")].find((span) => span.textContent === "CP")!.getBoundingClientRect();
      const ring = hex.querySelector("svg.gate-ring")!.getBoundingClientRect();
      const apart = (a: DOMRect, b: DOMRect) => a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top;
      expect(apart(word, badge), "the badge clears the word").toBe(true);
      expect(apart(ring, badge), "the badge clears the ring").toBe(true);
      // Inside the hex: the cell's box, less the slant at the badge's height.
      const box = hex.getBoundingClientRect();
      expect(badge.right).toBeLessThanOrEqual(box.right);
      expect(badge.bottom).toBeLessThanOrEqual(box.bottom);
    });
  });

  test("a cell's accessible name holds the word and the sub-word", async () => {
    mountApp({ fixture: seeded({ items: { "acme-demo-101": item(), "acme-demo-102": item({ n: 102, worker: null }) } }) });
    await screen.findByTestId("hex-acme-demo-102");
    expect(screen.getByTestId("hex-acme-demo-101").getAttribute("aria-label")).toMatch(/^WORKING · FIXING, acme-demo-101, /);
    expect(screen.getByTestId("hex-acme-demo-102").getAttribute("aria-label")).toMatch(/^WAITING FOR · @reviewer-a, acme-demo-102, /);
  });

  test("a cherry-pick wears the CP badge and says so in its name; MERGED draws its check; SKIPPED is struck", async () => {
    mountApp({
      fixture: seeded({
        items: {
          "acme-demo-101": item({ class: "cherry-pick" }),
          "acme-demo-102": item({ n: 102, class: "done", worker: null }),
          "acme-demo-103": item({ n: 103, class: "skipped", worker: null, pr: null }),
        },
      }),
    });
    await screen.findByTestId("hex-acme-demo-103");
    const pick = screen.getByTestId("hex-acme-demo-101");
    expect([...pick.querySelectorAll("span")].some((span) => span.textContent === "CP")).toBe(true);
    expect(pick.getAttribute("aria-label")).toMatch(/, cherry-pick, acme-demo-101, /);
    expect(screen.getByTestId("hex-acme-demo-102").querySelector("svg.cell-check path[pathLength='1']")).not.toBeNull();
    const skipped = screen.getByTestId("hex-acme-demo-103").querySelector(".word")!;
    expect(getComputedStyle(skipped).textDecorationLine).toBe("line-through");
  });

  test("a cell that flips to BLOCKED arrives once: it flashes, then stands still", async () => {
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-101": item() } }) });
    await screen.findByTestId("hex-acme-demo-101");
    expect(cellOf("acme-demo-101").classList.contains("is-arriving")).toBe(false);
    act(() => app.transport.apply({ items: { "acme-demo-101": { worker: { state: "blocked", port: 3101 } } } }));
    await waitFor(() => expect(cellOf("acme-demo-101").classList.contains("is-arriving")).toBe(true));
    await expect.poll(() => cellOf("acme-demo-101").classList.contains("is-arriving"), { timeout: 2000 }).toBe(false);
  });
});
