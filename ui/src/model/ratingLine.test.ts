import { describe, expect, test } from "vitest";
import type { Item } from "../protocol/generated/Item";
import type { Rating } from "../protocol/generated/Rating";
import type { StoredQuestion } from "./types";
import { ratingLine, startRowHost } from "./ratingLine";

const CLASSES = { c1: "haiku", c2: "sonnet", c3: "opus", c4: "fable" };

const signals: NonNullable<Rating["signals"]> = { size: "one", clarity: "exact", novelty: "extend", risk: "none", tests: "present" };

/** A waiting Item whose rating came back: board 4.5's #102. */
const rated: Pick<Item, "class" | "tier" | "rating" | "startOn" | "worker"> = {
  class: "todo",
  tier: "c2/high",
  rating: { tier: "c2/high", signals } as unknown as Rating,
  worker: null,
};

// Board 4.5 (Ruling R48, spec §5.4: "one line: size, risk, the proposed flow, the model and the machine").
describe("ratingLine", () => {
  test("after_the_rating_the_panel_says_size_risk_flow_model_and_machine", () => {
    expect(ratingLine({ ...rated, startOn: { tier: null, host: "WSL Ubuntu" } }, { classes: CLASSES, rowHost: null })).toBe(
      "size small · risk low · flow Feature (proposed) · model sonnet · machine WSL Ubuntu",
    );
    // The machine the open start card's row names, when the Item has no choice of its own.
    expect(ratingLine(rated, { classes: CLASSES, rowHost: "This machine" })).toBe("size small · risk low · flow Feature (proposed) · model sonnet · machine This machine");
    // A row's own choice of Tier wins over the rating's.
    expect(ratingLine({ ...rated, startOn: { tier: "c3/high", host: null } }, { classes: CLASSES, rowHost: null })).toBe("size small · risk low · flow Feature (proposed) · model opus");
  });

  test("the_line_names_the_items_own_flow (P3's D11 lifted)", () => {
    // The engine proposed Quick fix: the line names it by the repository's name for it.
    expect(ratingLine(rated, { classes: CLASSES, rowHost: null, flowName: "Quick fix" })).toBe("size small · risk low · flow Quick fix (proposed) · model sonnet");
  });

  test("a flow the user picked is no proposal (Task 16 M-4)", () => {
    expect(ratingLine(rated, { classes: CLASSES, rowHost: null, flowName: "Research", picked: true })).toBe("size small · risk low · flow Research · model sonnet");
  });

  test("no_machine_is_guessed_and_a_rating_without_signals_says_what_it_has", () => {
    // The HUD never works out the dispatch's choice: no machine is named until one is chosen.
    expect(ratingLine(rated, { classes: CLASSES, rowHost: null })).toBe("size small · risk low · flow Feature (proposed) · model sonnet");
    expect(ratingLine({ ...rated, rating: { tier: "c2/high" } as unknown as Rating }, { classes: null, rowHost: null })).toBe("flow Feature (proposed) · model c2");
  });

  test("before_the_rating_and_once_started_there_is_no_line", () => {
    expect(ratingLine({ class: "todo", worker: null }, { classes: CLASSES, rowHost: null })).toBeNull();
    expect(ratingLine({ ...rated, worker: { state: "working", port: 3101, host: "This machine" } }, { classes: CLASSES, rowHost: null })).toBeNull();
    expect(ratingLine({ ...rated, class: "in-review" }, { classes: CLASSES, rowHost: null })).toBeNull();
  });
});

describe("startRowHost", () => {
  const card = (status: string, rows: { item: string; host: string | null }[]) => ({ kind: "start", status, rows }) as unknown as StoredQuestion;

  test("the_open_start_cards_row_names_the_machine", () => {
    expect(startRowHost([card("open", [{ item: "acme-demo-102", host: "WSL Ubuntu" }])], "acme-demo-102" as never)).toBe("WSL Ubuntu");
    expect(startRowHost([card("answered", [{ item: "acme-demo-102", host: "WSL Ubuntu" }])], "acme-demo-102" as never)).toBeNull();
    expect(startRowHost([card("open", [{ item: "acme-demo-104", host: "WSL Ubuntu" }])], "acme-demo-102" as never)).toBeNull();
    expect(startRowHost([], "acme-demo-102" as never)).toBeNull();
  });
});
