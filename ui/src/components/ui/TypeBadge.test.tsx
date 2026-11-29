import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { TypeBadge } from "./TypeBadge";

afterEach(unmountAll);

test("TypeBadge renders the type as a plain badge, not a link", async () => {
  render(
    <h2>
      <TypeBadge>FEATURE</TypeBadge>Add the export button
    </h2>,
  );
  const badge = screen.getByText("FEATURE");
  expect(badge.localName).toBe("span");
  expect(screen.queryByRole("link")).toBeNull();
  // `.type-badge.m`: a 22px mono box on the cyan tint, set 10px before the title.
  const style = getComputedStyle(badge);
  expect(style.height).toBe("22px");
  expect(style.marginRight).toBe("10px");
  expect(style.backgroundColor).toBe("rgb(13, 42, 58)");
  expect(style.color).toBe("rgb(79, 216, 255)");
  expect(style.borderTopColor).toBe("rgb(30, 58, 82)");
  expect(style.fontFamily).toContain("Share Tech Mono");
  // 12px on a desktop, 14px on the phone.
  await atWindow(DESKTOP_WINDOW, () => expect(style.fontSize).toBe("12px"));
  await atWindow(PHONE_WINDOW, () => expect(style.fontSize).toBe("14px"));
  expect(style.fontWeight).toBe("400");
});
