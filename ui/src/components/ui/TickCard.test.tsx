import { render, screen } from "@testing-library/react";
import { useState } from "react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { TickCard } from "./TickCard";

afterEach(unmountAll);

function Harness({ presses }: { presses: boolean[] }) {
  const [ticked, setTicked] = useState(false);
  return (
    <ul>
      <TickCard ticked={ticked} data-testid="card">
        <TickCard.Head
          label="Agents may run on Ubuntu"
          checked={ticked}
          onChange={(next) => {
            presses.push(next);
            setTicked(next);
          }}
          name="Ubuntu"
          facts="WSL"
          tick="agents may run here"
        />
        <TickCard.Note>Not ticked: nothing is installed here.</TickCard.Note>
      </TickCard>
    </ul>
  );
}

test("the head is one named check box: a press ticks it, and the card takes the accent's edge", async () => {
  const presses: boolean[] = [];
  render(<Harness presses={presses} />);
  const box = screen.getByRole("checkbox", {
    name: "Agents may run on Ubuntu",
  });
  const card = screen.getByTestId("card");
  const unticked = getComputedStyle(card).borderTopColor;
  // Unticked, the card is dimmed in its edge and its name, never in its words: they keep 4.5:1 (board 0.1).
  expect(getComputedStyle(card).opacity).toBe("1");
  const name = screen.getByText("Ubuntu");
  const dimName = getComputedStyle(name).color;
  expect(getComputedStyle(screen.getByText("Not ticked: nothing is installed here.")).color).toBe("rgb(143, 166, 186)");
  await userEvent.click(box);
  expect(presses).toEqual([true]);
  expect((box as HTMLInputElement).checked).toBe(true);
  expect(getComputedStyle(card).borderTopColor).not.toBe(unticked);
  expect(getComputedStyle(name).color).not.toBe(dimName);
  expect(screen.getByText("· WSL")).toBeTruthy();
  expect(screen.getByText("Not ticked: nothing is installed here.").tagName).toBe("P");
});

test("on a phone the head is a 44px touch target", async () => {
  render(<Harness presses={[]} />);
  await atWindow(PHONE_WINDOW, () => {
    const head = screen.getByRole("checkbox").closest("label")!;
    expect(head.getBoundingClientRect().height).toBeGreaterThanOrEqual(44);
  });
});

test("a read-only tick shows its state and takes no press", async () => {
  const presses: boolean[] = [];
  render(
    <ul>
      <TickCard ticked>
        <TickCard.Head label="Agents may run on box" checked disabled onChange={(next) => presses.push(next)} name="box" tick="agents may run here" />
      </TickCard>
    </ul>,
  );
  const box = screen.getByRole("checkbox", { name: "Agents may run on box" }) as HTMLInputElement;
  expect([box.checked, box.disabled]).toEqual([true, true]);
  await userEvent.click(box, { force: true }).catch(() => {});
  expect(presses).toEqual([]);
});

test("the row frame is a ruled row with no box of its own (board 3.4)", () => {
  render(
    <ul>
      <TickCard ticked={false} frame="row" data-testid="row">
        <TickCard.Head label="Connect acme/demo" checked={false} onChange={() => {}} name="acme/demo" facts="~/Repositories/demo" />
      </TickCard>
    </ul>,
  );
  const row = getComputedStyle(screen.getByTestId("row"));
  expect([row.borderTopWidth, row.borderLeftWidth]).toEqual(["1px", "0px"]);
  expect(screen.getByRole("checkbox", { name: "Connect acme/demo" })).toBeTruthy();
});

test("`.Columns`: two columns side by side under a rule (board 3.9); one under the other on a phone", async () => {
  render(
    <ul>
      <TickCard ticked>
        <TickCard.Columns data-testid="columns">
          <TickCard.Column data-testid="left">steppers</TickCard.Column>
          <TickCard.Column data-testid="right">room</TickCard.Column>
        </TickCard.Columns>
      </TickCard>
    </ul>,
  );
  const [columns, left, right] = ["columns", "left", "right"].map((id) => screen.getByTestId(id));
  expect(getComputedStyle(columns!).borderTopWidth).toBe("1px");
  await atWindow(DESKTOP_WINDOW, () => {
    expect(right!.getBoundingClientRect().left).toBeGreaterThan(left!.getBoundingClientRect().right);
  });
  await atWindow(PHONE_WINDOW, () => {
    expect(right!.getBoundingClientRect().top).toBeGreaterThanOrEqual(left!.getBoundingClientRect().bottom);
  });
});
