import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { ScrollPage } from "./ScrollPage";

afterEach(unmountAll);

/** A ScrollPage in a `#root` as `main.tsx` mounts the HUD, holding a column taller than the window. */
function mountTall() {
  const root = document.body.appendChild(Object.assign(document.createElement("div"), { id: "root" }));
  render(
    <ScrollPage data-testid="page">
      <div style={{ height: "300vh" }} data-testid="column" />
    </ScrollPage>,
    { container: root },
  );
  return screen.getByTestId("page");
}

test("at the wide breakpoint a ScrollPage is the window's height and scrolls what is taller, to the window's edge", async () => {
  await atWindow(DESKTOP_WINDOW, () => {
    const page = mountTall();
    expect(getComputedStyle(page).overflowY).toBe("auto");
    expect(page.clientHeight).toBe(window.innerHeight);
    expect(page.scrollHeight).toBeGreaterThan(page.clientHeight);
    expect(page.getBoundingClientRect().right).toBe(window.innerWidth);
    page.scrollTop = page.scrollHeight;
    expect(screen.getByTestId("column").getBoundingClientRect().bottom).toBe(window.innerHeight);
  });
});

test("below the wide breakpoint a ScrollPage is as tall as its content: the page scrolls", async () => {
  await atWindow(PHONE_WINDOW, () => {
    const page = mountTall();
    expect(getComputedStyle(page).overflowY).toBe("visible");
    expect(page.scrollHeight).toBe(page.clientHeight);
  });
});
