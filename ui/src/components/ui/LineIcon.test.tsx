import { render } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { LineIcon } from "./LineIcon";

afterEach(unmountAll);

test("LineIcon draws its paths as round-capped lines in the current colour, hidden from assistive technology", () => {
  const { container } = render(
    <p style={{ color: "rgb(1, 2, 3)" }}>
      <LineIcon size={20}>
        <path d="M6 6l12 12" />
      </LineIcon>
      <LineIcon size={16} tone="accent">
        <path d="M6 6l12 12" />
      </LineIcon>
    </p>,
  );
  const [plain, cyan] = [...container.querySelectorAll("svg")];
  expect([plain?.getAttribute("aria-hidden"), plain?.getAttribute("width"), plain?.getAttribute("viewBox")]).toEqual(["true", "20", "0 0 24 24"]);
  const look = getComputedStyle(plain!);
  expect([look.fill, look.stroke, look.strokeWidth, look.strokeLinecap, look.strokeLinejoin]).toEqual(["none", "rgb(1, 2, 3)", "1.8px", "round", "round"]);
  expect(getComputedStyle(cyan!).stroke).toBe("rgb(79, 216, 255)");
});
