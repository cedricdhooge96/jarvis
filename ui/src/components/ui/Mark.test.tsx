import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { Mark } from "./Mark";

afterEach(unmountAll);

const GREEN = "rgb(91, 227, 154)";
const RED = "rgb(255, 90, 102)";

test("a mark shows its sign in its colour and says its word to assistive technology; none keeps the same width", () => {
  render(
    <ul>
      <li data-testid="ok">
        <Mark mark="ok" word="done" />
      </li>
      <li data-testid="bad">
        <Mark mark="bad" word="failed" />
      </li>
      <li data-testid="none">
        <Mark mark={null} />
      </li>
    </ul>,
  );
  const of = (id: string) => screen.getByTestId(id).firstElementChild as HTMLElement;

  expect([of("ok").querySelector("[aria-hidden=true]")?.textContent, of("ok").querySelector(".sr-only")?.textContent, getComputedStyle(of("ok")).color]).toEqual(["✓", "done", GREEN]);
  expect([of("bad").querySelector("[aria-hidden=true]")?.textContent, of("bad").querySelector(".sr-only")?.textContent, getComputedStyle(of("bad")).color]).toEqual(["✗", "failed", RED]);
  expect(of("none").textContent).toBe("");
  expect(of("none").getAttribute("aria-hidden")).toBe("true");
  expect(of("none").getBoundingClientRect().width).toBe(of("ok").getBoundingClientRect().width);
  expect(of("ok").getBoundingClientRect().width).toBe(16);
});
