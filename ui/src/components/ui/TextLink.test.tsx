import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, PHONE_WINDOW, unmountAll } from "../test-support";
import { PRESSED } from "./pressed";
import { TextLink } from "./TextLink";

afterEach(unmountAll);

test("TextLink is a plain link that opens outside the HUD, not as a navigation", () => {
  const opened: string[] = [];
  render(
    <TextLink href="https://github.com/acme/demo" open={(url) => opened.push(url)}>
      acme/demo
    </TextLink>,
  );
  const link = screen.getByRole("link", { name: "acme/demo" });
  expect(link.getAttribute("href")).toBe("https://github.com/acme/demo");
  expect([...link.attributes].map(({ name }) => name).filter((name) => name.startsWith("aria-"))).toEqual([]);
  expect(link.children).toHaveLength(0);
  expect(getComputedStyle(link).color).toBe("rgb(79, 216, 255)");

  const click = new MouseEvent("click", { bubbles: true, cancelable: true });
  fireEvent(link, click);
  fireEvent(link, new MouseEvent("auxclick", { bubbles: true, cancelable: true, button: 1 }));

  expect(click.defaultPrevented).toBe(true);
  expect(opened).toEqual(["https://github.com/acme/demo", "https://github.com/acme/demo"]);
});

test("TextLink.Download saves its file in the browser: no opener, the press look of a link", () => {
  render(
    <TextLink.Download href="blob:spec" name="spec.pdf">
      spec.pdf
    </TextLink.Download>,
  );
  const link = screen.getByRole("link", { name: "spec.pdf" });
  expect([link.getAttribute("href"), link.getAttribute("download")]).toEqual(["blob:spec", "spec.pdf"]);
  const click = new MouseEvent("click", { bubbles: true, cancelable: true });
  fireEvent(link, click);
  expect(click.defaultPrevented).toBe(false);
  expect(link.className).toContain(PRESSED.accent);
  expect(getComputedStyle(link).color).toBe("rgb(79, 216, 255)");
});

test("TextLink.Download carries its caller's data attributes and name", () => {
  render(
    <TextLink.Download href="blob:copy" name="acme.json" data-action="save-profile-copy" aria-label="Save a copy of acme">
      Save a copy
    </TextLink.Download>,
  );
  const link = screen.getByRole("link", { name: "Save a copy of acme" });
  expect([link.dataset["action"], link.getAttribute("download"), link.textContent]).toEqual(["save-profile-copy", "acme.json", "Save a copy"]);
});

test("TextLink is underlined in cyan", () => {
  render(<TextLink href="http://localhost:3105/runs">localhost:3105/runs</TextLink>);
  const link = screen.getByRole("link", { name: "localhost:3105/runs" });
  expect(getComputedStyle(link).textDecorationLine).toBe("underline");
  expect(getComputedStyle(link).color).toBe("rgb(79, 216, 255)");
});

test("TextLink's label look is board 6.1's link: mono cyan capitals with no underline, still opened outside the HUD", () => {
  const opened: string[] = [];
  render(
    <TextLink look="label" href="https://github.com/acme/demo/pull/120" open={(url) => opened.push(url)}>
      Open the PR
    </TextLink>,
  );
  const link = screen.getByRole("link", { name: "Open the PR" });
  const look = getComputedStyle(link);
  expect([look.color, look.textTransform, look.textDecorationLine, look.fontSize, look.fontFamily.includes("Share Tech Mono")]).toEqual([
    "rgb(79, 216, 255)",
    "uppercase",
    "none",
    "12px",
    true,
  ]);
  fireEvent.click(link);
  expect(opened).toEqual(["https://github.com/acme/demo/pull/120"]);
});

test("TextLink's button look is board 7.4's GET TAILSCALE: an outlined button's look, still opened outside the HUD", () => {
  const opened: string[] = [];
  render(
    <TextLink href="https://tailscale.com/download" look="button" open={(url) => opened.push(url)}>
      Get Tailscale
    </TextLink>,
  );
  const link = screen.getByRole("link", { name: "Get Tailscale" });
  const look = getComputedStyle(link);
  expect([look.borderTopStyle, look.borderTopColor, look.textDecorationLine]).toEqual(["solid", "rgb(79, 216, 255)", "none"]);
  fireEvent.click(link);
  expect(opened).toEqual(["https://tailscale.com/download"]);
});

test("an inline TextLink in a list line keeps a 44px touch target on a phone without growing its line (a made part's #51)", async () => {
  render(
    <ul style={{ width: "300px", lineHeight: "22px", fontSize: "14px" }}>
      <li data-testid="plain">The export endpoint</li>
      <li data-testid="linked">
        One migration · <TextLink href="https://github.com/acme/demo/issues/51" look="inline">#51</TextLink>
      </li>
    </ul>,
  );
  await atWindow(PHONE_WINDOW, () => {
    const plain = screen.getByTestId("plain").getBoundingClientRect().height;
    expect(screen.getByTestId("linked").getBoundingClientRect().height).toBe(plain);
    const link = screen.getByRole("link", { name: "#51" });
    const { width, height } = link.getBoundingClientRect();
    expect([width >= 44, height]).toEqual([true, 44]);
  });
});
