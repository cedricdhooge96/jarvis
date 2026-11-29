import { act, screen, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import { mountApp, OTHER_ITEM, SAMPLES, seeded, seedWith, unmountAll } from "./test-support";

afterEach(unmountAll);

function freeAnswer(id: string): HTMLInputElement {
  return within(screen.getByTestId(`question-${id}`)).getByRole("textbox", { name: "Free answer" });
}

test("prefills the free answer only for a text question", async () => {
  mountApp({
    fixture: seeded({
      questions: { "acme-demo-101-1": SAMPLES.confirm, "acme-demo-101-2": { ...SAMPLES.text, askedAt: "2026-10-28T09:31:00Z" } },
    }),
  });
  await screen.findByTestId("question-acme-demo-101-2");

  expect(freeAnswer("acme-demo-101-1").id).toBe("answer-acme-demo-101-1");
  expect(freeAnswer("acme-demo-101-1").value).toBe("");
  expect(freeAnswer("acme-demo-101-2").value).toBe("runs.csv");
  expect([freeAnswer("acme-demo-101-2").name, freeAnswer("acme-demo-101-2").autocomplete]).toEqual(["answer", "off"]);
});

test("keeps focus, value and caret in the free answer across a snapshot", async () => {
  const app = mountApp({ fixture: seedWith() });
  await screen.findByTestId("question-acme-demo-101-1");
  await userEvent.click(freeAnswer("acme-demo-101-1"));
  await userEvent.keyboard("Next{ArrowLeft}");

  act(() => app.transport.apply({ items: { "acme-demo-101": { next: "waits for review" } } }));

  const field = freeAnswer("acme-demo-101-1");
  expect(document.activeElement).toBe(field);
  expect(field.value).toBe("Next");
  expect([field.selectionStart, field.selectionEnd]).toEqual([3, 3]);
});

test("a typed answer survives an engine restart and a snapshot that reorders the cards", async () => {
  const app = mountApp({ fixture: seedWith() });
  await screen.findByTestId("question-acme-demo-101-1");
  await userEvent.type(freeAnswer("acme-demo-101-1"), "Next to the filter");

  act(() => app.transport.restart());
  act(() =>
    app.transport.apply({
      questions: { "acme-demo-101-2": { ...SAMPLES.choice, question: "Which label does the button get?", askedAt: "2026-10-28T09:35:00Z" } },
    }),
  );
  await screen.findByTestId("question-acme-demo-101-2");

  // The newer card stacks above; the older one keeps what was typed into it.
  const cards = [...screen.getByTestId("question-acme-demo-101-1").parentElement!.querySelectorAll("[data-testid^='question-']")];
  expect(cards.map((card) => card.getAttribute("data-testid"))).toEqual(["question-acme-demo-101-2", "question-acme-demo-101-1"]);
  expect(freeAnswer("acme-demo-101-1").value).toBe("Next to the filter");
  expect(freeAnswer("acme-demo-101-2").value).toBe("");
});

test("a typed answer survives its card leaving the column while another item is selected", async () => {
  mountApp({ fixture: seedWith({ items: { "acme-demo-102": OTHER_ITEM } }) });
  await screen.findByTestId("question-acme-demo-101-1");
  await userEvent.type(freeAnswer("acme-demo-101-1"), "Next to the filter");

  await userEvent.click(screen.getByTestId("hex-acme-demo-102"));
  expect(screen.queryByTestId("question-acme-demo-101-1")).toBeNull();
  await userEvent.click(screen.getByTestId("hex-acme-demo-101"));

  expect(freeAnswer("acme-demo-101-1").value).toBe("Next to the filter");
});
