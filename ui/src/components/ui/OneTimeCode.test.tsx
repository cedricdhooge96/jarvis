import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { OneTimeCode } from "./OneTimeCode";

afterEach(unmountAll);

test("OneTimeCode is the large mono code to type elsewhere, its groups kept whole: 36px on the phone, 60px on a desktop", async () => {
  render(<OneTimeCode data-part="pair-code">ABCD 2345</OneTimeCode>);
  const code = screen.getByText("ABCD 2345");
  const style = getComputedStyle(code);
  expect(code.localName).toBe("p");
  expect(code.dataset["part"]).toBe("pair-code");
  expect(style.fontFamily).toMatch(/^"Share Tech Mono"/);
  await atWindow(PHONE_WINDOW, () => expect([getComputedStyle(code).fontSize, style.color]).toEqual(["36px", "rgb(220, 234, 245)"]));
  await atWindow(DESKTOP_WINDOW, () => expect(getComputedStyle(code).fontSize).toBe("60px"));
  // Selectable, so it can be copied as well as read.
  expect(style.userSelect).not.toBe("none");
});

test("on a column narrower than the code it wraps between its groups, never past the edge", () => {
  render(
    <div style={{ width: "120px" }} data-testid="column">
      <OneTimeCode>ABCD 2345</OneTimeCode>
    </div>,
  );
  const column = screen.getByTestId("column");
  const code = screen.getByText("ABCD 2345");
  expect(code.scrollWidth).toBeLessThanOrEqual(column.clientWidth);
  expect(code.getBoundingClientRect().right).toBeLessThanOrEqual(column.getBoundingClientRect().right);
  // Two lines, a group on each.
  expect(code.getBoundingClientRect().height).toBeGreaterThan(1.5 * Number.parseFloat(getComputedStyle(code).lineHeight));
});

test("a group alone wider than its column breaks inside it rather than run past the edge", () => {
  render(
    <div style={{ width: "60px" }} data-testid="column">
      <OneTimeCode>ABCD 2345</OneTimeCode>
    </div>,
  );
  const column = screen.getByTestId("column");
  const code = screen.getByText("ABCD 2345");
  expect(getComputedStyle(code).overflowWrap).toBe("anywhere");
  expect(code.scrollWidth).toBeLessThanOrEqual(column.clientWidth);
  // More lines than groups: a group broke.
  expect(code.getBoundingClientRect().height).toBeGreaterThan(2.5 * Number.parseFloat(getComputedStyle(code).lineHeight));
});

test("a tool row's code is 20px in the accent, its groups kept whole (board 3.3)", () => {
  render(<OneTimeCode size="row">ABCD-1234</OneTimeCode>);
  const style = getComputedStyle(screen.getByText("ABCD-1234"));
  expect([style.fontSize, style.color]).toEqual(["20px", "rgb(79, 216, 255)"]);
});
