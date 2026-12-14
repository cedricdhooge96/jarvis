import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { Banner } from "./Banner";

afterEach(unmountAll);

test("Banner is a status region", () => {
  render(
    <>
      <Banner tone="danger" place="hud" data-testid="banner">
        Answer not sent: io
      </Banner>
      <Banner tone="progress" as="div" data-testid="engine-status">
        <p>Starting the engine…</p>
      </Banner>
      <Banner tone="attention" role="alert">
        Engine out of date
      </Banner>
    </>,
  );
  const notice = screen.getByTestId("banner");
  expect(notice.localName).toBe("p");
  expect(notice.getAttribute("role")).toBe("status");
  expect(screen.getAllByRole("status").map((region) => region.textContent)).toEqual([
    "Answer not sent: io",
    "Starting the engine…",
  ]);
  expect(screen.getByRole("alert").textContent).toBe("Engine out of date");
  expect(screen.getByTestId("engine-status").localName).toBe("div");
  // `place="hud"` takes the HUD grid's banner row; left out, it takes no cell.
  expect(getComputedStyle(notice).gridRowStart).toBe("banner");
  expect(getComputedStyle(screen.getByRole("alert")).gridRowStart).toBe("auto");
  // Each tone frames the banner in its colour token.
  expect(getComputedStyle(notice).borderTopColor).toBe("rgb(255, 90, 102)");
  expect(getComputedStyle(screen.getByTestId("engine-status")).borderTopColor).toBe("rgb(42, 143, 176)");
  expect(getComputedStyle(screen.getByRole("alert")).borderTopColor).toBe("rgb(242, 184, 75)");
});

// D6 (P3-C, board 6.6): the paused banner is work Jarvis holds: a slate edge on the hex cell's ground.
test("Banner's held tone frames it in slate on the cell's ground", () => {
  render(
    <Banner tone="held" data-testid="held">
      Paused
    </Banner>,
  );
  const look = getComputedStyle(screen.getByTestId("held"));
  expect([look.borderTopColor, look.backgroundColor, look.color]).toEqual(["rgb(58, 82, 102)", "rgb(12, 28, 42)", "rgb(220, 234, 245)"]);
});

// D8 (P3-E A, board 7.1): the next-day strip says what happened while the user was away: a cyan edge on the panel.
test("Banner's news tone frames it in cyan on the panel's ground", () => {
  render(
    <Banner tone="news" data-testid="news">
      While you were away
    </Banner>,
  );
  const look = getComputedStyle(screen.getByTestId("news"));
  expect([look.borderTopColor, look.backgroundColor, look.color]).toEqual(["rgb(79, 216, 255)", "rgb(11, 22, 34)", "rgb(220, 234, 245)"]);
});

test("Banner.Row lays a banner's line and its button side by side on a desktop, stacked on the phone", async () => {
  render(
    <Banner tone="attention" as="div">
      <Banner.Row data-testid="row">
        <p>A new Question waits for you.</p>
      </Banner.Row>
    </Banner>,
  );
  const row = screen.getByTestId("row");
  expect(row.localName).toBe("div");
  const style = getComputedStyle(row);
  await atWindow(DESKTOP_WINDOW, () => expect([style.display, style.flexDirection, style.flexWrap, style.alignItems]).toEqual(["flex", "row", "wrap", "center"]));
  await atWindow(PHONE_WINDOW, () => expect([style.display, style.flexDirection, style.alignItems]).toEqual(["flex", "column", "stretch"]));
});

// Boards R.6 and R.8 (`.ban`): an icon before the words, in a row, 10px apart, its top on the first line's.
test("Banner's icon sits before its words in a row", () => {
  render(
    <Banner tone="attention" icon={<svg data-testid="icon" width="16" height="16" />}>
      Stale: this draft is for an older commit.
    </Banner>,
  );
  const ink = screen.getByTestId("icon").parentElement!;
  expect(getComputedStyle(ink).color).toBe("rgb(242, 184, 75)");
  const row = ink.parentElement!;
  const style = getComputedStyle(row);
  expect([style.display, style.columnGap, style.alignItems]).toEqual(["flex", "10px", "flex-start"]);
  expect(row.textContent).toBe("Stale: this draft is for an older commit.");
});
