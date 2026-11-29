import { render, screen } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { Badge } from "./Badge";

afterEach(unmountAll);

test("Badge opens its link through open on click and on middle-click, never as a navigation", async () => {
  const opened: string[] = [];
  const url = "https://github.com/acme/demo/pull/5072";
  const before = window.location.href;
  render(<Badge link={{ label: "PR #5072 (components, merged)", url }} open={(target) => opened.push(target)} />);
  const link = screen.getByRole("link", { name: "PR #5072 (components, merged)" });
  // The href stays for assistive technology; the parts read kind, number and note.
  expect(link.getAttribute("href")).toBe(url);
  expect(link.textContent).toBe("PR#5072components, merged");

  const clicked = new MouseEvent("click", { bubbles: true, cancelable: true, button: 0 });
  link.dispatchEvent(clicked);
  expect(clicked.defaultPrevented).toBe(true);
  const middle = new MouseEvent("auxclick", { bubbles: true, cancelable: true, button: 1 });
  link.dispatchEvent(middle);
  expect(middle.defaultPrevented).toBe(true);
  // A real middle-click, as the browser sends it.
  await userEvent.click(link, { button: "middle" });
  expect(opened).toEqual([url, url, url]);
  expect(window.location.href).toBe(before);
});

test("Badge shows a label with no number whole, with an arrow", () => {
  render(<Badge link={{ label: "Design spec", url: "https://www.figma.com/file/abc" }} open={() => {}} />);
  const link = screen.getByRole("link", { name: "Design spec" });
  expect(link.textContent).toBe("Design spec");
  expect(link.querySelector("svg")).not.toBeNull();
});

test("Badge's kind and note are 12px on a desktop, 14px on the phone", async () => {
  render(<Badge link={{ label: "PR #5072 (components, merged)", url: "https://github.com/acme/demo/pull/5072" }} open={() => {}} />);
  const kind = getComputedStyle(screen.getByText("PR"));
  const note = getComputedStyle(screen.getByText("components, merged"));
  await atWindow(DESKTOP_WINDOW, () => expect([kind.fontSize, note.fontSize]).toEqual(["12px", "12px"]));
  await atWindow(PHONE_WINDOW, () => expect([kind.fontSize, note.fontSize]).toEqual(["14px", "14px"]));
});
