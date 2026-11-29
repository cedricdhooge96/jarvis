import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { openLink } from "../transport/opener";
import { Links } from "./Links";
import { unmountAll } from "./test-support";

afterEach(unmountAll);

const LINKS = [
  { label: "PR #5072 (components, merged)", url: "https://github.com/acme/demo/pull/5072" },
  { label: "Design spec", url: "https://www.figma.com/file/abc" },
  { label: "Not safe", url: "javascript:alert(1)" },
];

test("a link click opens the URL through the injected opener, not the webview", () => {
  const opened: string[] = [];
  render(<Links links={LINKS} open={(url) => opened.push(url)} />);
  const link = screen.getByRole("link", { name: "PR #5072 (components, merged)" });
  expect(link.getAttribute("href")).toBe("https://github.com/acme/demo/pull/5072");

  const event = new MouseEvent("click", { bubbles: true, cancelable: true });
  fireEvent(link, event);
  expect(event.defaultPrevented).toBe(true);
  expect(opened).toEqual(["https://github.com/acme/demo/pull/5072"]);
});

test("only https links show", () => {
  render(<Links links={LINKS} open={() => {}} />);
  expect(screen.getAllByRole("link").map((link) => link.getAttribute("href"))).toEqual([
    "https://github.com/acme/demo/pull/5072",
    "https://www.figma.com/file/abc",
  ]);
});

test("outside Tauri (a plain browser, the fixture transport) a link opens in a new tab", () => {
  const open = vi.spyOn(window, "open").mockReturnValue(null);
  openLink("https://github.com/acme/demo/pull/5072");
  expect(open).toHaveBeenCalledWith("https://github.com/acme/demo/pull/5072", "_blank", "noopener");
});
