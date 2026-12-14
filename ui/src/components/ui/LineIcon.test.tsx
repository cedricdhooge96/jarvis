import { render } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { LineIcon, WarningIcon } from "./LineIcon";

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

// The Review desk Task 19b fix round 1: boards R.6's and R.8's gold banners start with a 16px warning triangle.
test("WarningIcon is the boards' 16px triangle with its mark", () => {
  const { container } = render(<WarningIcon />);
  const svg = container.querySelector("svg")!;
  expect([svg.getAttribute("width"), svg.getAttribute("aria-hidden")]).toEqual(["16", "true"]);
  expect(svg.querySelector("path")?.getAttribute("d")).toBe("M12 3l9.75 18h-19.5z M12 9.75v5.25 M12 17.4v1.2");
});
