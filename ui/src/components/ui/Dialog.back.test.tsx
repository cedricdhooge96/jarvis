import { render, screen, within } from "@testing-library/react";
import { createRef } from "react";
import { page, userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { Dialog } from "./Dialog";

/*
 * `Dialog.Back`: a `page`'s second screen below the wide breakpoint (Settings' section on the
 * phone): Back and the screen's heading, which takes the focus the caller gives it.
 */

const VIEWPORT = [window.innerWidth, window.innerHeight] as const;

afterEach(async () => {
  unmountAll();
  await page.viewport(...VIEWPORT);
});

test("Back is a 44px button carrying the caller's attributes, beside the screen's heading, which the caller can focus", async () => {
  await page.viewport(390, 844);
  const pressed: string[] = [];
  const heading = createRef<HTMLHeadingElement>();
  render(
    <Dialog open onClose={() => {}} returnFocus={{ current: null }} size="page">
      <Dialog.Title>Settings</Dialog.Title>
      <Dialog.Main>
        <Dialog.Back heading="Hosts" headingRef={heading} data-action="back-to-sections" onClick={() => pressed.push("back")} />
      </Dialog.Main>
    </Dialog>,
  );
  const dialog = screen.getByRole("dialog", { name: "Settings" });
  const back = within(dialog).getByRole("button", { name: "Back" });
  const title = within(dialog).getByRole("heading", { name: "Hosts", level: 3 });

  heading.current?.focus();
  const focused = document.activeElement === title;
  await userEvent.click(back);

  expect(focused).toBe(true);
  expect(title.tabIndex).toBe(-1);
  expect(back.dataset["action"]).toBe("back-to-sections");
  expect(back.getBoundingClientRect().height).toBeGreaterThanOrEqual(44);
  expect(back.getBoundingClientRect().width).toBeGreaterThanOrEqual(44);
  // A bordered chevron, as Close is bordered (S-f).
  expect([back.querySelector("svg") !== null, getComputedStyle(back).borderTopWidth]).toEqual([true, "1px"]);
  expect(pressed).toEqual(["back"]);
  // The heading wears the dialog title's face, and no focus ring: it is no control.
  expect(getComputedStyle(title).fontFamily).toBe(getComputedStyle(within(dialog).getByRole("heading", { name: "Settings" })).fontFamily);
  expect(getComputedStyle(title).outlineStyle).toBe("none");
});
