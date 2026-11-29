import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { Meter } from "./Meter";

afterEach(cleanup);

// Board 5.13: "7 days", a 6px bar in the line colour with the gold fill to the percent, "85 %" in the text colour.
test("a meter shows its label, a bar filled to its percent and the number", () => {
  render(<Meter label="7 days" percent={85} />);
  const meter = screen.getByRole("meter", { name: "7 days" });
  expect(meter.getAttribute("aria-valuenow")).toBe("85");
  expect(meter.getAttribute("aria-valuemin")).toBe("0");
  expect(meter.getAttribute("aria-valuemax")).toBe("100");
  expect(meter.getAttribute("aria-valuetext")).toBe("85 %");
  expect(meter.textContent).toBe("7 days85 %");
  const [track, number] = [meter.querySelector<HTMLElement>("[data-part=track]")!, screen.getByText("85 %")];
  const fill = track.firstElementChild as HTMLElement;
  expect(track.getBoundingClientRect().height).toBe(6);
  expect(getComputedStyle(track).backgroundColor).toBe("rgb(30, 58, 82)");
  expect(getComputedStyle(fill).backgroundColor).toBe("rgb(242, 184, 75)");
  expect(Math.round((fill.getBoundingClientRect().width / track.getBoundingClientRect().width) * 100)).toBe(85);
  expect(getComputedStyle(number).color).toBe("rgb(220, 234, 245)");
});

test("a percent is rounded for its words and kept on the bar", () => {
  render(<Meter label="5 hours" percent={62.4} />);
  expect(screen.getByRole("meter").getAttribute("aria-valuetext")).toBe("62 %");
  cleanup();
  render(<Meter label="5 hours" percent={140} />);
  const fill = screen.getByRole("meter").querySelector<HTMLElement>("[data-part=track]")!.firstElementChild as HTMLElement;
  expect(fill.getBoundingClientRect().width).toBe(fill.parentElement!.getBoundingClientRect().width);
  expect(screen.getByRole("meter").getAttribute("aria-valuenow")).toBe("100");
});

// The usage card hands the Question's typed `window.percent` straight to the meter (windowOf and its clamp are gone):
// the meter alone keeps it from 0 to 100.
test("a percent below 0 or above 100 is kept on the bar: 0 to 100", () => {
  render(<Meter label="7 days" percent={-4} />);
  expect(screen.getByRole("meter").getAttribute("aria-valuenow")).toBe("0");
  cleanup();
  render(<Meter label="7 days" percent={130} />);
  expect(screen.getByRole("meter").getAttribute("aria-valuenow")).toBe("100");
});

// Board 5.16's meters (user-flow P3 Task 17): the window's name and its number on one line over an 8px bar filled in the
// accent; a window that cannot be read says "unknown", with an empty bar and no value.
test("a stacked meter puts its label and number over an 8px bar in the accent", () => {
  render(<Meter look="stacked" label="5 hours" percent={64} />);
  const meter = screen.getByRole("meter", { name: "5 hours" });
  expect(meter.textContent).toBe("5 hours64 %");
  const track = meter.querySelector<HTMLElement>("[data-part=track]")!;
  const fill = track.firstElementChild as HTMLElement;
  expect(track.getBoundingClientRect().height).toBe(8);
  expect(getComputedStyle(fill).backgroundColor).toBe("rgb(79, 216, 255)");
  expect(track.getBoundingClientRect().top).toBeGreaterThan(screen.getByText("64 %").getBoundingClientRect().bottom - 1);
});

test("a meter with no percent says unknown, with no value", () => {
  render(<Meter look="stacked" label="7 days" percent={null} />);
  const meter = screen.getByRole("meter", { name: "7 days" });
  expect(meter.getAttribute("aria-valuenow")).toBeNull();
  expect(meter.getAttribute("aria-valuetext")).toBe("unknown");
  expect(meter.textContent).toBe("7 daysunknown");
  const fill = meter.querySelector<HTMLElement>("[data-part=track]")!.firstElementChild as HTMLElement;
  expect(fill.getBoundingClientRect().width).toBe(0);
});
