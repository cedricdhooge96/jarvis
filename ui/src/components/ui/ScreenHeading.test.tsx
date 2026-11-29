import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { ScreenHeading } from "./ScreenHeading";

afterEach(unmountAll);

test("a screen's one heading, in the display face: 18px on a desktop, 16px on a phone", async () => {
  render(<ScreenHeading>Where do agents run?</ScreenHeading>);
  const heading = screen.getByRole("heading", {
    level: 1,
    name: "Where do agents run?",
  });
  expect(getComputedStyle(heading).fontFamily).toContain("Orbitron");
  await atWindow(DESKTOP_WINDOW, () => expect(getComputedStyle(heading).fontSize).toBe("18px"));
  await atWindow(PHONE_WINDOW, () => expect(getComputedStyle(heading).fontSize).toBe("16px"));
});
