import { render } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { Together } from "./Together";

afterEach(unmountAll);

test("Together keeps its words on one line: the box breaks before them, never inside", () => {
  render(
    <div style={{ width: 120 }}>
      Feature <Together>· open the flow builder</Together>
    </div>,
  );
  const together = document.querySelector<HTMLElement>("[data-part=together]")!;
  expect(getComputedStyle(together).whiteSpace).toBe("nowrap");
  expect(together.getClientRects()).toHaveLength(1);
});
