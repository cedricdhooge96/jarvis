import { render } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { SizeLine } from "./SizeLine";

afterEach(unmountAll);

test("a size under its limit is muted words; over it says Too large in the danger tone", () => {
  render(
    <div>
      <SizeLine data-part="a" bytes={1300} limit={64 * 1024} />
      <SizeLine data-part="b" bytes={66660} limit={64 * 1024} />
    </div>,
  );
  const [under, over] = [document.querySelector<HTMLElement>("[data-part=a]")!, document.querySelector<HTMLElement>("[data-part=b]")!];
  expect([under.textContent, under.dataset["tone"]]).toEqual(["1.3 KiB of 64 KiB", "muted"]);
  expect([over.textContent, over.dataset["tone"]]).toEqual(["Too large: 65.1 KiB of 64 KiB", "danger"]);
  expect(getComputedStyle(over).color).not.toBe(getComputedStyle(under).color);
});
