import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { PrList } from "./PrList";

afterEach(unmountAll);

const LINES = [
  { key: "acme/api#482", pr: "api #482", title: "Bump spring-boot from 3.4 to 3.5", author: "dependabot" },
  { key: "acme/engine-core#324", pr: "engine-core #324", title: "Add a timeout to the example runner", author: "teammate-a" },
];

test("PrList is board R.1's PR lines: the PR in the muted mono face, its title, its author; the titles line up", () => {
  render(<PrList lines={LINES} aria-label="Open requests" linePart="review-request" />);
  const items = screen.getAllByRole("listitem");

  expect(screen.getByRole("list", { name: "Open requests" })).toBeTruthy();
  expect(items.map((item) => [...item.children].map((part) => part.textContent))).toEqual([
    ["api #482", "Bump spring-boot from 3.4 to 3.5", "dependabot"],
    ["engine-core #324", "Add a timeout to the example runner", "teammate-a"],
  ]);
  expect(items.map((item) => item.dataset["part"])).toEqual(["review-request", "review-request"]);
  expect(getComputedStyle(items[0]!.children[0]!).fontFamily).toMatch(/Mono/);
  const lefts = items.map((item) => Math.round(item.children[1]!.getBoundingClientRect().left));
  expect(new Set(lefts).size).toBe(1);
});
