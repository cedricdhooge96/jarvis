import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import type { Question } from "../protocol/generated/Question";
import "../index.css";
import { item, mountApp, SAMPLES, seeded, unmountAll } from "./test-support";

afterEach(unmountAll);

/** A rating `choice` about Item `n`, asked at minute `minute`. */
function rating(n: number, text: string, minute: number): Question {
  return { ...SAMPLES.choice, item: `acme-demo-${n}`, question: text, askedAt: `2026-10-28T09:${String(minute).padStart(2, "0")}:00Z` } as Question;
}

/**
 * Two open batches: `run` holds #101 and #102, `b2` (epic #40) holds #103; none started. #101 has two rating
 * Questions, #103 one; #102, selected first, has none.
 */
function twoBatches() {
  const fixture = seeded({
    items: {
      "acme-demo-101": item({ n: 101, class: "todo", worker: null, pr: null }),
      "acme-demo-102": item({ n: 102, class: "todo", worker: null, pr: null }),
      "acme-demo-103": item({ n: 103, class: "todo", batch: "b2", worker: null, pr: null }),
    },
    questions: {
      "acme-demo-101-1": rating(101, "Where does the button go?", 30),
      "acme-demo-101-2": rating(101, "Which label?", 31),
      "acme-demo-103-1": rating(103, "Which column first?", 32),
    },
  });
  const run = fixture.hud.workspace.batches["run"]!;
  fixture.hud.workspace.batches = {
    run: { ...run, name: "iteration 12", mark: "I12", beganAt: 2 },
    b2: { ...run, id: "b2", name: "epic #40", mark: "E40", source: { type: "epic", ref: "acme/demo#40" }, beganAt: 3 },
  };
  return fixture;
}

/** The hive's press that selects Item `id`. */
function cell(id: string): HTMLElement {
  return screen.getByTestId("hive").querySelector<HTMLElement>(`[data-action=select][data-item="${id}"]`)!;
}

/** The open question cards in the column, by Question id. */
function cards(): string[] {
  const column = document.querySelector<HTMLElement>("[data-part=question]")!;
  return [...column.querySelectorAll<HTMLElement>("article[data-testid^='question-']")].map((card) => card.dataset["testid"]!.replace(/^question-/, ""));
}

describe("the focus queue (issue #13)", () => {
  test("shows one rating card at a time with the queue's count, and Skip for now puts it last", async () => {
    mountApp({ fixture: twoBatches() });
    await screen.findByTestId("hex-acme-demo-102");
    await act(async () => fireEvent.click(cell("acme-demo-102")));
    await waitFor(() => expect(cards()).toEqual(["acme-demo-101-1"]));
    const card = screen.getByTestId("question-acme-demo-101-1");
    expect(card.textContent).toContain("QUESTION 1 of 3 · 2 Items");

    await userEvent.click(within(card).getByRole("button", { name: "Skip for now" }));

    await waitFor(() => expect(cards()).toEqual(["acme-demo-101-2"]));
    expect(screen.getByTestId("question-acme-demo-101-2").textContent).toContain("QUESTION 1 of 3 · 2 Items");
  });

  test("shows the selected Item's first rating card", async () => {
    mountApp({ fixture: twoBatches() });
    await screen.findByTestId("hex-acme-demo-103");
    await act(async () => fireEvent.click(cell("acme-demo-103")));
    await waitFor(() => expect(cards()).toEqual(["acme-demo-103-1"]));
    expect(screen.getByTestId("question-acme-demo-103-1").textContent).toContain("QUESTION 3 of 3 · 2 Items");
  });
});

describe("the batch filter on the questions (issue #13)", () => {
  test("a batch chip shows only its Items' Questions, and the reactor counts its cells", async () => {
    mountApp({ fixture: twoBatches() });
    const chips = await screen.findByRole("radiogroup", { name: "Show" });
    await userEvent.click(within(chips).getByRole("radio", { name: /^epic #40/ }));

    await waitFor(() => expect(cards()).toEqual(["acme-demo-103-1"]));
    expect(screen.getByTestId("question-acme-demo-103-1").textContent).toContain("QUESTION");
    expect(screen.getByTestId("question-acme-demo-103-1").textContent).not.toContain("of 3");
    expect(screen.queryByText("Open questions on")).toBeNull();
    expect(document.querySelector("[data-part=counts]")?.textContent).toContain("1 need you");
  });

  test("a chip with no Item selects nothing from another batch", async () => {
    const fixture = twoBatches();
    fixture.hud.workspace.batches["b3"] = { ...fixture.hud.workspace.batches["b2"]!, id: "b3", name: "empty list", mark: "LIST", beganAt: 4 };
    mountApp({ fixture });
    const chips = await screen.findByRole("radiogroup", { name: "Show" });
    await userEvent.click(within(chips).getByRole("radio", { name: /^empty list/ }));

    await waitFor(() => expect(cards()).toEqual([]));
    expect(document.querySelector("[data-part=tldr]")?.childElementCount).toBe(0);
  });
});
