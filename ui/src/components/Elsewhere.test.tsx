import { render, screen } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../index.css";
import type { ItemId } from "../protocol/generated/ItemId";
import { Elsewhere } from "./Elsewhere";
import { atWindow, DESKTOP_WINDOW, unmountAll } from "./test-support";

afterEach(unmountAll);

function twoItems(onSelect: (id: ItemId) => void) {
  render(
    <Elsewhere
      items={[
        { id: "acme-demo-101", name: "demo-101", count: 1 },
        { id: "acme-demo-102", name: "demo-102", count: 3 },
      ]}
      onSelect={onSelect}
    />,
  );
}

test("Elsewhere names each Item once, with its count past one, and selects the one pressed", async () => {
  await atWindow(DESKTOP_WINDOW, async () => {
    const selected: ItemId[] = [];
    twoItems((id) => selected.push(id));

    expect(screen.getAllByRole("button").map((name) => name.textContent)).toEqual(["demo-101", "demo-102 (3)"]);
    await userEvent.click(screen.getByRole("button", { name: "demo-102 (3)" }));
    expect(selected).toEqual(["acme-demo-102"]);
  });
});

test("Elsewhere is a desktop's line: a phone lists every open card in its Needs you list instead (board 7.6)", () => {
  twoItems(() => {});
  expect(screen.queryAllByRole("button")).toEqual([]);
});

test("Elsewhere draws nothing when the selection hides no Question", () => {
  const { container } = render(<Elsewhere items={[]} onSelect={() => {}} />);
  expect(container.childElementCount).toBe(0);
});
