import { render, screen } from "@testing-library/react";
import { useState } from "react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, PHONE_WINDOW, unmountAll } from "../test-support";
import { TickList } from "./TickList";

afterEach(unmountAll);

const ITEMS = [
  { value: "acme/demo#102", label: "#102 Add CSV export" },
  { value: "acme/demo#104", label: "#104 Date format in exports" },
];

function Harness({ changes }: { changes: [string, boolean][] }) {
  const [values, setValues] = useState<ReadonlySet<string>>(new Set(["acme/demo#102"]));
  return (
    <TickList
      label="Open issues"
      items={ITEMS}
      values={values}
      onToggle={(value, ticked) => {
        changes.push([value, ticked]);
        setValues((was) => {
          const next = new Set(was);
          if (ticked) {
            next.add(value);
          } else {
            next.delete(value);
          }
          return next;
        });
      }}
    />
  );
}

test("a named list of rows to tick: a press on a row's words ticks it, again unticks it", async () => {
  const changes: [string, boolean][] = [];
  render(<Harness changes={changes} />);
  const list = screen.getByRole("list", { name: "Open issues" });
  const boxes = screen.getAllByRole("checkbox");
  expect(boxes.map((each) => (each as HTMLInputElement).checked)).toEqual([true, false]);
  expect(list.contains(boxes[0]!)).toBe(true);
  await userEvent.click(screen.getByText("#104 Date format in exports"));
  await userEvent.click(screen.getByRole("checkbox", { name: "#102 Add CSV export" }));
  expect(changes).toEqual([
    ["acme/demo#104", true],
    ["acme/demo#102", false],
  ]);
  expect(boxes.map((each) => (each as HTMLInputElement).checked)).toEqual([false, true]);
});

test("each row is 44px tall on a phone", async () => {
  render(<Harness changes={[]} />);
  await atWindow(PHONE_WINDOW, () => {
    for (const box of screen.getAllByRole("checkbox")) {
      expect(box.closest("label")!.getBoundingClientRect().height).toBeGreaterThanOrEqual(44);
    }
  });
});

test("the drawn box fills in the accent with its tick once ticked; the unseen check box covers the row", () => {
  render(<Harness changes={[]} />);
  const [ticked, open] = screen.getAllByRole("checkbox");
  const box = (input: HTMLElement) => getComputedStyle(input.nextElementSibling!);
  expect(box(ticked!).backgroundColor).toBe("rgb(79, 216, 255)");
  expect(box(open!).backgroundColor).not.toBe("rgb(79, 216, 255)");
  const row = ticked!.closest("label")!.getBoundingClientRect();
  const input = ticked!.getBoundingClientRect();
  expect([input.width, input.height]).toEqual([row.width, row.height]);
});

test("a done row has no box: its words, then its link (a REPORT card's made step)", () => {
  render(
    <TickList
      label="Next steps"
      items={[
        { value: "0", label: "Stream the rows", done: { link: "#41", href: "https://github.com/acme/demo/issues/41" } },
        { value: "1", label: "Raise the timeout" },
      ]}
      values={new Set(["1"])}
      onToggle={() => {}}
    />,
  );
  expect(screen.getAllByRole("checkbox")).toHaveLength(1);
  expect(screen.getByRole("checkbox", { name: "Raise the timeout" })).toBeTruthy();
  const link = screen.getByRole("link", { name: "#41" });
  expect(link.getAttribute("href")).toBe("https://github.com/acme/demo/issues/41");
  expect(link.closest("[data-done]")?.textContent).toBe("Stream the rows#41");
});
