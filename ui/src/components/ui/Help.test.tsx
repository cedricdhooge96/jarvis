import { render, screen } from "@testing-library/react";
import { useRef } from "react";
import { page, userEvent } from "vitest/browser";
import { afterEach, expect, test, vi } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { Help } from "./Help";

afterEach(unmountAll);

const WORDS = "A folder of a monorepo with checks of its own: its install, its checks and its dev server run there.";

function Helped({ words = WORDS }: { words?: string | undefined }) {
  return (
    <div>
      <p data-testid="row">
        <span>Parts</span>
        <Help about="Parts" words={words} />
      </p>
      <p data-testid="below">The row under it.</p>
      <Button>Elsewhere</Button>
    </div>
  );
}

const help = () => screen.getByRole("button", { name: "Help: Parts" });
const words = () => document.querySelector<HTMLElement>("[data-part=help]")!;
const shows = () => words().matches(":popover-open");

// Issue #61: the ? shows its words at once, in a popover anchored to it, never under the row: nothing moves.
test("a ? named Help: <what>, its words tied by aria-describedby; hover shows them at once over the page, nothing moves", async () => {
  render(<Helped />);
  expect(help().localName).toBe("button");
  expect(help().getAttribute("aria-describedby")).toBe(words().id);
  expect(words().textContent).toBe(WORDS);
  expect([help().getAttribute("aria-expanded"), shows()]).toEqual(["false", false]);
  const below = screen.getByTestId("below").getBoundingClientRect().top;

  await userEvent.hover(help());
  await vi.waitFor(() => expect(shows()).toBe(true));
  expect(help().getAttribute("aria-expanded")).toBe("true");
  // It floats: the row under the ? stays where it was, and the words sit just under the ?.
  expect(screen.getByTestId("below").getBoundingClientRect().top).toBe(below);
  expect(words().getBoundingClientRect().top).toBeGreaterThanOrEqual(help().getBoundingClientRect().bottom);
  expect(words().getBoundingClientRect().top - help().getBoundingClientRect().bottom).toBeLessThanOrEqual(8);

  // The pointer travels onto the words (the bridge) and they stay, so their text can be selected.
  await userEvent.hover(words());
  await new Promise((done) => setTimeout(done, 400));
  expect(shows()).toBe(true);
  expect(getComputedStyle(words()).userSelect).not.toBe("none");

  // Away from both, they go.
  await userEvent.hover(screen.getByText("Parts"));
  await vi.waitFor(() => expect(shows()).toBe(false));
  expect(help().getAttribute("aria-expanded")).toBe("false");
});

test("a keyboard focus shows the words at once, Escape closes them, and so does the focus leaving", async () => {
  render(<Helped />);
  await userEvent.keyboard("{Tab}");
  expect(document.activeElement).toBe(help());
  expect(shows()).toBe(true);
  await userEvent.keyboard("{Escape}");
  expect(shows()).toBe(false);
  expect(document.activeElement).toBe(help());

  // Enter pins them; Tab away closes them.
  await userEvent.keyboard("{Enter}");
  expect(shows()).toBe(true);
  await userEvent.keyboard("{Tab}");
  expect(shows()).toBe(false);
});

test("on a phone a tap toggles the words, a tap outside closes them; the ? is a 44px target; the words stay inside the window", async () => {
  await atWindow(PHONE_WINDOW, async () => {
    render(
      <div style={{ display: "flex", justifyContent: "flex-end" }}>
        <Helped words={`${WORDS} ${WORDS} ${WORDS}`} />
      </div>,
    );
    const box = help().getBoundingClientRect();
    expect([box.width, box.height]).toEqual([44, 44]);
    await userEvent.click(help());
    expect(shows()).toBe(true);
    const shown = words().getBoundingClientRect();
    expect(shown.left).toBeGreaterThanOrEqual(8);
    expect(shown.right).toBeLessThanOrEqual(PHONE_WINDOW[0] - 8);
    // A second tap closes them.
    await userEvent.click(help());
    expect(shows()).toBe(false);
    await userEvent.click(help());
    expect(shows()).toBe(true);
    // A tap outside closes them.
    await userEvent.click(screen.getByTestId("below"));
    expect(shows()).toBe(false);
  });
});

test("the words wrap at 36rem at most, scroll past their height, and flip over the ? at the window's foot", async () => {
  await atWindow(DESKTOP_WINDOW, async () => {
    render(
      <div style={{ position: "fixed", bottom: 8, left: 8 }}>
        <Helped words={Array.from({ length: 40 }, () => WORDS).join(" ")} />
      </div>,
    );
    await userEvent.click(help());
    const shown = words().getBoundingClientRect();
    const rem = Number.parseFloat(getComputedStyle(document.documentElement).fontSize);
    expect(shown.width).toBeLessThanOrEqual(36 * rem);
    expect(shown.width).toBeGreaterThanOrEqual(22 * rem);
    expect(words().scrollHeight).toBeGreaterThan(words().clientHeight);
    expect(getComputedStyle(words()).overflowY).toBe("auto");
    // No room under the ?: over it, inside the window.
    expect(shown.bottom).toBeLessThanOrEqual(help().getBoundingClientRect().top);
    expect(shown.top).toBeGreaterThanOrEqual(8);
  });
});

test("in a Dialog, Escape closes the open words only; the next Escape is the dialog's", async () => {
  const closes: string[] = [];
  function InDialog() {
    const opener = useRef<HTMLButtonElement>(null);
    return (
      <>
        <Button ref={opener}>Open</Button>
        <Dialog open onClose={() => closes.push("closed")} returnFocus={opener}>
          <Dialog.Title>Settings</Dialog.Title>
          <Helped />
        </Dialog>
      </>
    );
  }
  render(<InDialog />);
  await userEvent.click(help());
  expect(shows()).toBe(true);
  await userEvent.keyboard("{Escape}");
  expect([shows(), closes]).toEqual([false, []]);
  await userEvent.keyboard("{Escape}");
  expect(closes).toEqual(["closed"]);
});

test("with no words there is no ? and no words", () => {
  render(<Helped words="" />);
  expect(screen.queryByRole("button", { name: "Help: Parts" })).toBeNull();
  expect(document.querySelector("[data-part=help]")).toBeNull();
});

test("the ? is the accent's 24px box, tinted while its words show", async () => {
  await page.viewport(...DESKTOP_WINDOW);
  render(<Helped />);
  const box = help().firstElementChild as HTMLElement;
  expect([box.textContent, box.getAttribute("aria-hidden"), box.getBoundingClientRect().width]).toEqual(["?", "true", 24]);
  const shut = getComputedStyle(box).backgroundColor;
  await userEvent.click(help());
  expect(getComputedStyle(box).borderColor).toBe("rgb(79, 216, 255)");
  expect(getComputedStyle(box).backgroundColor).not.toBe(shut);
});
