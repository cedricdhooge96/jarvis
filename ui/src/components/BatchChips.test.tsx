import { screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import { atWindow, DESKTOP_WINDOW, item, mountApp, PHONE_WINDOW, SAMPLES, seeded, unmountAll } from "./test-support";

afterEach(unmountAll);

/**
 * Board 5.1's workspace: the seeded batch `run` (iteration 12), epic #40 (`b2`), a done list (`b3`) and a loose Item.
 * The engine's `itemViews` carry each Item's mark; the fake engine derives them from the batches' marks.
 */
function boardWorkspace() {
  const fixture = seeded({
    items: {
      "acme-demo-101": item({ n: 101, class: "todo", worker: null, pr: null }),
      "acme-demo-102": item({ n: 102, class: "done", batch: "b2", worker: null }),
      "acme-demo-103": item({ n: 103, class: "todo", batch: "b2", worker: null, pr: null }),
      "acme-demo-104": item({ n: 104, class: "done", batch: "b3", worker: null }),
    },
  });
  const run = fixture.hud.workspace.batches["run"]!;
  fixture.hud.workspace.batches = {
    run: { ...run, name: "iteration 12", mark: "I12", beganAt: 2 },
    b2: { ...run, id: "b2", name: "epic #40", mark: "E40", source: { type: "epic", ref: "acme/demo#40" }, beganAt: 3 },
    b3: { ...run, id: "b3", name: "fixes list", mark: "LIST", source: { type: "list", refs: ["acme/demo#104"] }, state: "done", beganAt: 1 },
  };
  fixture.hud.items["acme-demo-105"] = { ...SAMPLES.item, n: 105, class: "todo", worker: null, pr: null };
  return fixture;
}

describe("the batch chips (board 5.1, D4)", () => {
  test("a_done_batch_chip_is_green_with_its_word", async () => {
    mountApp({ fixture: boardWorkspace() });
    const chips = await screen.findByRole("radiogroup", { name: "Show" });
    const names = within(chips)
      .getAllByRole("radio")
      .map((chip) => chip.getAttribute("aria-label") ?? chip.textContent);
    expect(names).toEqual(["All", "fixes list · 1/1 · done", "iteration 12 · 0/1", "epic #40 · 1/2", "loose · 1"]);
    const done = within(chips).getByRole("radio", { name: "fixes list · 1/1 · done" });
    expect(done.dataset["tone"]).toBe("done");
    expect(getComputedStyle(done).color).toBe("rgb(91, 227, 154)");
  });

  test("a_chip_filters_the_hive", async () => {
    mountApp({ fixture: boardWorkspace() });
    const chips = await screen.findByRole("radiogroup", { name: "Show" });
    const cells = () => [...screen.getByTestId("hive").querySelectorAll<HTMLElement>("[data-action=select]")].map((cell) => cell.dataset["item"]);
    expect(cells().toSorted()).toEqual(["acme-demo-101", "acme-demo-102", "acme-demo-103", "acme-demo-104", "acme-demo-105"]);
    await userEvent.click(within(chips).getByRole("radio", { name: "epic #40 · 1/2" }));
    await waitFor(() => expect(cells().toSorted()).toEqual(["acme-demo-102", "acme-demo-103"]));
    await userEvent.click(within(chips).getByRole("radio", { name: "loose · 1" }));
    await waitFor(() => expect(cells()).toEqual(["acme-demo-105"]));
    await userEvent.click(within(chips).getByRole("radio", { name: "All" }));
    await waitFor(() => expect(cells()).toHaveLength(5));
  });

  test("each_cell_carries_its_batch_mark", async () => {
    await atWindow(DESKTOP_WINDOW, async () => {
      mountApp({ fixture: boardWorkspace() });
      await screen.findByRole("radiogroup", { name: "Show" });
      const mark = (id: string) => screen.getByTestId(`hex-${id}`).querySelector("[data-part=mark]")?.textContent;
      expect([mark("acme-demo-101"), mark("acme-demo-102"), mark("acme-demo-104"), mark("acme-demo-105")]).toEqual(["I12", "E40", "LIST", "LOOSE"]);
    });
  });

  // I3: one batch alone shows its progress.
  test("one_batch_alone_shows_its_chip", async () => {
    mountApp({ fixture: seeded({ items: { "acme-demo-101": item() } }) });
    const chips = await screen.findByRole("radiogroup", { name: "Show" });
    expect(within(chips).getAllByRole("radio").map((chip) => chip.getAttribute("aria-label") ?? chip.textContent)).toEqual(["All", "My iteration · 0/1"]);
  });
});

describe("the phone's folded hive (board 7.6, Ruling R9)", () => {
  test("a fresh phone page folds the hive under its head, Open ▾ opens it", async () => {
    await atWindow(PHONE_WINDOW, async () => {
      mountApp({ fixture: "working", hiveFolded: true });
      const toggle = await screen.findByRole("button", { name: "Open the hive" });
      expect(toggle.textContent).toBe("Open ▾");
      expect(screen.getByTestId("hive").checkVisibility()).toBe(false);
      // Board 7.6: the folded hive peeks at its six most urgent cells, each its number only; a press selects it.
      const peek = [...document.querySelectorAll<HTMLElement>("[data-part=hive-peek] [data-action=select]")];
      expect(peek).toHaveLength(6);
      expect(peek.every((cell) => /^#\d+$/.test(cell.innerText))).toBe(true);
      await userEvent.click(peek[1]!);
      expect(peek[1]!.getAttribute("aria-pressed")).toBe("true");
      await userEvent.click(toggle);
      expect(screen.getByRole("button", { name: "Fold the hive" }).getAttribute("aria-expanded")).toBe("true");
      expect(screen.getByTestId("hive").checkVisibility()).toBe(true);
      expect(document.querySelector("[data-part=hive-peek]")).toBeNull();
      // The page keeps the viewer's choice.
      expect(window.localStorage.getItem("jarvisHud.hiveOpen")).toBe("true");
    });
  });

  test("the head carries the usage line on a phone, the reactor's line on a desktop", async () => {
    await atWindow(PHONE_WINDOW, async () => {
      mountApp({ fixture: "working", hiveFolded: true });
      await screen.findByRole("button", { name: "Open the hive" });
      const head = document.querySelector<HTMLElement>("[data-part=hive-label] p")!;
      expect(head.innerText).toMatch(/^Hive · \d+ items · 1 request · 5h 64% · 7d 38%$/i);
      expect(document.querySelector<HTMLElement>("[data-part=usage]")!.checkVisibility()).toBe(false);
    });
    unmountAll();
    await atWindow(DESKTOP_WINDOW, async () => {
      mountApp({ fixture: "working", hiveFolded: true });
      await screen.findByTestId("hive");
      // A desktop shows the field whatever the key says, and the usage line under the reactor.
      expect(screen.getByTestId("hive").checkVisibility()).toBe(true);
      expect(screen.getByRole("button", { name: "Open the hive", hidden: true }).checkVisibility()).toBe(false);
      expect(document.querySelector<HTMLElement>("[data-part=usage]")!.checkVisibility()).toBe(true);
      expect(document.querySelector<HTMLElement>("[data-part=hive-label] p")!.innerText).toMatch(/^Hive · \d+ items · 1 request$/i);
    });
  });
});
