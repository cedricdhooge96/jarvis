import { render, screen } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../index.css";
import type { ItemId } from "../protocol/generated/ItemId";
import { Elsewhere } from "./Elsewhere";
import { unmountAll } from "./test-support";

afterEach(unmountAll);

test("Elsewhere names each Item once, with its count past one, and selects the one pressed", async () => {
  const selected: ItemId[] = [];
  render(
    <Elsewhere
      items={[
        { id: "acme-demo-101", name: "demo-101", count: 1 },
        { id: "acme-demo-102", name: "demo-102", count: 3 },
      ]}
      onSelect={(id) => selected.push(id)}
    />,
  );

  expect(screen.getAllByRole("button").map((name) => name.textContent)).toEqual(["demo-101", "demo-102 (3)"]);
  await userEvent.click(screen.getByRole("button", { name: "demo-102 (3)" }));
  expect(selected).toEqual(["acme-demo-102"]);
});

test("Elsewhere draws nothing when the selection hides no Question", () => {
  const { container } = render(<Elsewhere items={[]} onSelect={() => {}} />);
  expect(container.childElementCount).toBe(0);
});
