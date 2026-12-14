import { render, screen } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { Button } from "./Button";

afterEach(unmountAll);

test("Button renders each variant, and aria-disabled keeps focus and clicks", async () => {
  const clicks: string[] = [];
  render(
    <>
      <Button variant="primary" onClick={() => clicks.push("primary")}>
        Send
      </Button>
      <Button onClick={() => clicks.push("secondary")}>Retry</Button>
      <Button variant="ghost">Expand</Button>
      <Button variant="danger">Stop</Button>
      <Button aria-disabled="true" onClick={() => clicks.push("merge")}>
        Merge now
      </Button>
    </>,
  );
  const look = (name: string) => getComputedStyle(screen.getByRole("button", { name }));
  // primary is filled, secondary outlined in cyan, ghost borderless, danger outlined in red.
  expect(look("Send").backgroundColor).toBe("rgb(79, 216, 255)");
  expect(look("Retry").backgroundColor).toBe("rgba(0, 0, 0, 0)");
  expect(look("Retry").borderTopColor).toBe("rgb(79, 216, 255)");
  expect(look("Expand").borderTopWidth).toBe("0px");
  expect(look("Stop").borderTopColor).toBe("rgb(255, 90, 102)");
  expect(look("Stop").color).toBe("rgb(255, 90, 102)");
  for (const name of ["Send", "Retry", "Expand", "Stop"]) {
    expect(screen.getByRole("button", { name }).getAttribute("type")).toBe("button");
  }

  // aria-disabled looks disabled, yet keeps its place in the tab order and still hears clicks.
  const merge = screen.getByRole("button", { name: "Merge now" });
  expect(look("Merge now").color).toBe("rgb(143, 166, 186)");
  expect(look("Merge now").borderTopColor).toBe("rgb(30, 58, 82)");
  expect(look("Merge now").cursor).toBe("not-allowed");
  merge.focus();
  expect(document.activeElement).toBe(merge);
  // Playwright treats aria-disabled as not actionable, so `force` skips that wait; the mouse click is real.
  await userEvent.click(merge, { force: true });
  await userEvent.click(screen.getByRole("button", { name: "Send" }));
  expect(clicks).toEqual(["merge", "primary"]);
});

test("Button's link and attention variants: the brief's More and the elsewhere line's Item names", async () => {
  render(
    <p>
      <Button variant="link">More ▾</Button>
      <Button variant="attention">demo-101</Button>
    </p>,
  );
  // `.brief-toggle.m`: borderless cyan capitals, 12px mono, 28px tall at least; a 44 by 44 hit area on the phone.
  const more = getComputedStyle(screen.getByRole("button", { name: "More ▾" }));
  expect([more.borderTopWidth, more.color, more.fontSize, more.textTransform, more.paddingLeft]).toEqual([
    "0px",
    "rgb(79, 216, 255)",
    "12px",
    "uppercase",
    "0px",
  ]);
  await atWindow(DESKTOP_WINDOW, () => expect([more.minHeight, more.minWidth]).toEqual(["28px", "0px"]));
  await atWindow(PHONE_WINDOW, () => expect([more.minHeight, more.minWidth]).toEqual(["44px", "44px"]));
  expect(more.fontFamily).toContain("Share Tech Mono");
  // `.elsewhere-item.m`: gold on its tint; it inherits the text's size and its 1.5 leading
  // (`font: inherit`), not the base button's `normal` (Ruling 5d).
  const gold = getComputedStyle(screen.getByRole("button", { name: "demo-101" }));
  expect([gold.borderTopColor, gold.backgroundColor, gold.color, gold.fontSize]).toEqual([
    "rgb(242, 184, 75)",
    "rgb(23, 19, 10)",
    "rgb(242, 184, 75)",
    "14px",
  ]);
  expect(gold.lineHeight).toBe(`${14 * 1.5}px`);
  expect(gold.fontFamily).toContain("Share Tech Mono");
});

test("Button's hover acts on a live button only: aria-disabled keeps the disabled look under the pointer", async () => {
  render(
    <>
      <Button>Retry</Button>
      <Button aria-disabled="true">Merge now</Button>
    </>,
  );
  const look = (name: string) => getComputedStyle(screen.getByRole("button", { name }));
  await userEvent.hover(screen.getByRole("button", { name: "Retry" }));
  expect([look("Retry").color, look("Retry").borderTopColor]).toEqual(["rgb(155, 232, 255)", "rgb(155, 232, 255)"]);

  // The muted look: `:hover:not(:disabled, [aria-disabled="true"])` leaves it muted on its line border.
  await userEvent.hover(screen.getByRole("button", { name: "Merge now" }), { force: true });
  expect([look("Merge now").color, look("Merge now").borderTopColor]).toEqual(["rgb(143, 166, 186)", "rgb(30, 58, 82)"]);
});

test("Button's dim variant is board 6.1's Wait: edged in the line colour, muted words that light on hover and fade when locked", async () => {
  render(
    <>
      <Button variant="dim">Wait</Button>
      <Button variant="dim" disabled>
        Later
      </Button>
    </>,
  );
  const look = (name: string) => getComputedStyle(screen.getByRole("button", { name }));
  expect([look("Wait").borderTopColor, look("Wait").color, look("Wait").backgroundColor, look("Wait").minHeight]).toEqual([
    "rgb(30, 58, 82)",
    "rgb(143, 166, 186)",
    "rgba(0, 0, 0, 0)",
    "44px",
  ]);
  expect([look("Wait").fontFamily.includes("Share Tech Mono"), look("Wait").textTransform]).toEqual([true, "uppercase"]);
  // Locked, its words fade: the lock reads apart from the rest look.
  expect([look("Later").borderTopColor, look("Later").cursor]).toEqual(["rgb(30, 58, 82)", "not-allowed"]);
  expect(look("Later").color, "the muted words at 60 %").toMatch(/ \/ 0\.6\)$/);
  await userEvent.hover(screen.getByRole("button", { name: "Wait" }));
  expect([look("Wait").borderTopColor, look("Wait").color]).toEqual(["rgb(143, 166, 186)", "rgb(220, 234, 245)"]);
});

test("Button's attention variants are the gold card's: Looks right filled gold (board P1-A), a test setup outlined gold (board 3.5)", () => {
  render(
    <>
      <Button variant="attention-primary">Looks right</Button>
      <Button variant="attention-secondary">Add a test setup as an Item</Button>
      <Button variant="attention-primary" disabled>
        Locked
      </Button>
    </>,
  );
  const look = (name: string) => getComputedStyle(screen.getByRole("button", { name }));
  const GOLD = "rgb(242, 184, 75)";
  expect([look("Looks right").backgroundColor, look("Looks right").borderTopColor, look("Looks right").color, look("Looks right").minHeight]).toEqual([GOLD, GOLD, "rgb(5, 9, 15)", "44px"]);
  expect([look("Add a test setup as an Item").backgroundColor, look("Add a test setup as an Item").borderTopColor, look("Add a test setup as an Item").color]).toEqual(["rgba(0, 0, 0, 0)", GOLD, GOLD]);
  expect([look("Looks right").textTransform, look("Add a test setup as an Item").textTransform]).toEqual(["uppercase", "uppercase"]);
  // Locked, the filled one loses its fill, as the primary does.
  expect([look("Locked").backgroundColor, look("Locked").cursor]).toEqual(["rgba(0, 0, 0, 0)", "not-allowed"]);
});

test("Button's plan variant: outlined in the plan's violet, filled violet while pressed (board 5.2's Change…)", () => {
  render(<Button variant="plan">Change…</Button>);

  const look = getComputedStyle(screen.getByRole("button", { name: "Change…" }));
  expect([look.backgroundColor, look.borderTopColor, look.color]).toEqual(["rgba(0, 0, 0, 0)", "rgb(195, 155, 255)", "rgb(195, 155, 255)"]);
});

test("Button's qa variant: outlined in the QA orange (board R.6's Run QA)", () => {
  render(<Button variant="qa">Run QA</Button>);

  const look = getComputedStyle(screen.getByRole("button", { name: "Run QA" }));
  expect([look.backgroundColor, look.borderTopColor, look.color]).toEqual(["rgba(0, 0, 0, 0)", "rgb(255, 140, 66)", "rgb(255, 140, 66)"]);
});

test("quiet (board 4.2's Continue without an issue): muted, underlined body words at the row's start, 44px tall on a phone", async () => {
  render(
    <div style={{ display: "flex", flexDirection: "column", width: 400 }}>
      <Button variant="quiet">Continue without an issue</Button>
    </div>,
  );
  const quiet = screen.getByRole("button", { name: "Continue without an issue" });
  const look = getComputedStyle(quiet);
  expect([look.color, look.textTransform, look.textDecorationLine, look.borderTopWidth]).toEqual(["rgb(143, 166, 186)", "none", "underline", "0px"]);
  expect(quiet.getBoundingClientRect().width).toBeLessThan(400);
  await atWindow(PHONE_WINDOW, () => expect(quiet.getBoundingClientRect().height).toBeGreaterThanOrEqual(44));
});

// Board 5.14 (P3 Task 17, Ruling R29): the Item panel's four commands stay one line at 1280 wide with the compact padding.
test("a compact boxed button has 8px side padding and 12px words on a desktop, a regular one 14px; a phone's are regular", async () => {
  render(
    <>
      <Button size="compact">Retry</Button>
      <Button variant="danger">Stop the agent</Button>
      <Button variant="ghost" size="compact">
        Expand
      </Button>
    </>,
  );
  const pad = (name: string) => getComputedStyle(screen.getByRole("button", { name })).paddingLeft;
  const size = (name: string) => getComputedStyle(screen.getByRole("button", { name })).fontSize;
  await atWindow(DESKTOP_WINDOW, () => {
    expect([pad("Retry"), pad("Stop the agent"), pad("Expand")]).toEqual(["8px", "14px", "12px"]);
    expect([size("Retry"), size("Stop the agent")]).toEqual(["12px", "14px"]);
    expect([screen.getByRole("button", { name: "Retry" }).getBoundingClientRect().height, screen.getByRole("button", { name: "Stop the agent" }).getBoundingClientRect().height]).toEqual([36, 44]);
  });
  await atWindow(PHONE_WINDOW, () => {
    expect([pad("Retry"), pad("Stop the agent")]).toEqual(["12px", "12px"]);
    expect([size("Retry"), size("Stop the agent")]).toEqual(["14px", "14px"]);
    expect(screen.getByRole("button", { name: "Retry" }).getBoundingClientRect().height).toBeGreaterThanOrEqual(44);
  });
});

test("a primary button with aria-pressed holds the pressed highlight (the DESIGN card's Approved, review M3)", () => {
  render(
    <>
      <Button variant="primary">Approve</Button>
      <Button variant="primary" aria-pressed>
        Approved
      </Button>
    </>,
  );
  const rest = getComputedStyle(screen.getByRole("button", { name: "Approve" })).backgroundColor;
  const held = getComputedStyle(screen.getByRole("button", { name: "Approved" })).backgroundColor;
  expect(held).not.toBe(rest);
  const probe = document.createElement("div");
  probe.style.backgroundColor = "var(--color-pressed)";
  document.body.append(probe);
  expect(held).toBe(getComputedStyle(probe).backgroundColor);
  probe.remove();
});

test("a locked pressed button drops the held highlight and keeps the disabled look (review m1)", () => {
  render(
    <>
      <Button variant="primary" aria-pressed disabled>
        Approved
      </Button>
      <Button variant="primary" disabled>
        Approve
      </Button>
    </>,
  );
  const held = getComputedStyle(screen.getByRole("button", { name: "Approved" }));
  const plain = getComputedStyle(screen.getByRole("button", { name: "Approve" }));
  expect([held.backgroundColor, held.borderTopColor, held.color]).toEqual([plain.backgroundColor, plain.borderTopColor, plain.color]);
});
