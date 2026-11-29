import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { MoveBox } from "./MoveBox";

afterEach(unmountAll);

test("MoveBox is board 6.4's next-move box: a row of words in a 1px box in the waiting-on-others colour", () => {
  render(
    <MoveBox data-part="next-move" data-testid="box">
      <span>Next move</span>
      <span>CI</span>
    </MoveBox>,
  );
  const box = screen.getByTestId("box");
  const style = getComputedStyle(box);

  expect(box.dataset["part"]).toBe("next-move");
  expect([style.borderTopWidth, style.borderTopStyle, style.borderTopColor]).toEqual(["1px", "solid", "rgb(42, 143, 176)"]);
  expect([style.display, style.alignItems, style.columnGap, style.padding]).toEqual(["flex", "center", "10px", "8px 10px"]);
});

test("MoveBox bare has no edge and no inset: a move with no owner", () => {
  render(<MoveBox look="bare" data-testid="bare">Merged</MoveBox>);
  const style = getComputedStyle(screen.getByTestId("bare"));
  expect([style.borderTopWidth, style.padding]).toEqual(["0px", "0px"]);
});
