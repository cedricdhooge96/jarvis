import { render, screen } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { Pressable } from "./Pressable";

afterEach(unmountAll);

test("Pressable is type=button, a toggle, and passes custom properties only", async () => {
  let pressed = 0;
  render(
    <form onSubmit={(event) => event.preventDefault()}>
      <Pressable variant="hex" selected={false} data-option="0" style={{ "--x": "12px" }} aria-label="TODO, acme-demo-102" onClick={() => (pressed += 1)}>
        TODO
      </Pressable>
      <Pressable variant="hex" selected aria-label="WORKING, acme-demo-101">
        WORKING
      </Pressable>
    </form>,
  );
  const cell = screen.getByRole("button", { name: "TODO, acme-demo-102" });
  // Inside a form it still presses, never submits.
  expect(cell.getAttribute("type")).toBe("button");
  expect(cell.dataset["option"]).toBe("0");
  expect(cell.style.getPropertyValue("--x")).toBe("12px");
  expect(cell.className).toBe("hx");
  await userEvent.click(cell);
  expect(pressed).toBe(1);

  // A hex is a toggle: its selection is aria-pressed.
  expect(cell.getAttribute("aria-pressed")).toBe("false");
  expect(screen.getByRole("button", { name: "WORKING, acme-demo-101" }).getAttribute("aria-pressed")).toBe("true");

  // @ts-expect-error -- a caller passes no classes.
  void (<Pressable variant="hex" className="text-danger" />);
  // @ts-expect-error -- style takes custom properties only.
  void (<Pressable variant="hex" style={{ color: "red" }} />);
  // @ts-expect-error -- the option row is OptionRow now (Ruling 8c).
  void (<Pressable variant="option" />);
  // @ts-expect-error -- the scope card went with the start screen; New batch's cards are ChoiceCards.
  void (<Pressable variant="scope-card" />);
  // @ts-expect-error -- a hex has no tone: its cell's state gives its ink (`HexCell`, Task 15).
  void (<Pressable variant="hex" tone="question" />);
});
