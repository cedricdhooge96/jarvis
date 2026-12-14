import { render, screen, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { MonoChip } from "./MonoChip";
import { StepCard } from "./StepCard";

afterEach(unmountAll);

const GOLD = "rgb(242, 184, 75)";

test("a group names its list; a card's name opens its step, its chips and control sit at its end", async () => {
  const opened: string[] = [];
  render(
    <StepCard.Group label="Plan">
      <StepCard data-step-card="plan" selected>
        <StepCard.Open number="5" name="Plan" summary="When the rating asks for a plan." onClick={() => opened.push("plan")} />
        <StepCard.Aside>
          <MonoChip.Here>This repo</MonoChip.Here>
          <StepCard.Decides decides="askMe" />
        </StepCard.Aside>
      </StepCard>
      <StepCard.Slot>+ Your step</StepCard.Slot>
    </StepCard.Group>,
  );
  const group = screen.getByRole("group", { name: "Plan" });
  expect(within(group).getAllByRole("listitem")).toHaveLength(2);
  const card = group.querySelector<HTMLElement>("[data-step-card=plan]")!;
  expect(card.dataset["selected"]).toBe("true");
  expect([...card.querySelectorAll("[data-part]")].map((part) => part.getAttribute("data-part"))).toEqual(["step-number", "step-name", "step-summary", "this-repo", "decides"]);
  await userEvent.click(within(card).getByRole("button", { name: /Plan/ }));
  expect(opened).toEqual(["plan"]);
  expect(group.querySelector("[data-part=your-step]")?.textContent).toBe("+ Your step");
});

test("the decides chip: Auto neutral, You gold; with onToggle a button that changes in place", async () => {
  let toggled = 0;
  render(
    <div>
      <StepCard.Decides decides="automatic" />
      <StepCard.Decides decides="askMe" aria-label="Who decides step 5 Plan: You" onToggle={() => (toggled += 1)} />
    </div>,
  );
  const [auto, you] = [...document.querySelectorAll<HTMLElement>("[data-part=decides]")];
  expect([auto?.textContent, auto?.tagName, getComputedStyle(auto!).color === GOLD]).toEqual(["Auto", "SPAN", false]);
  expect([you?.textContent, you?.tagName, getComputedStyle(you!).color]).toEqual(["You", "BUTTON", GOLD]);
  await userEvent.click(screen.getByRole("button", { name: "Who decides step 5 Plan: You" }));
  expect(toggled).toBe(1);
});

test("Required: the lock and the word, in place of the switch", () => {
  render(<StepCard.Required />);
  const required = document.querySelector<HTMLElement>("[data-part=required]")!;
  expect(required.textContent).toBe("Required");
  expect(required.querySelector("svg")).not.toBeNull();
});

test("an add slot is the dashed row as a button: it names its point and opens the own-step editor (user-flow P4 Task 14)", async () => {
  const added: string[] = [];
  render(
    <StepCard.Group label="Build">
      <StepCard.AddSlot data-point="after implement" aria-label="+ Your step after implement" onClick={() => added.push("after implement")}>
        + Your step
      </StepCard.AddSlot>
    </StepCard.Group>,
  );
  const slot = document.querySelector<HTMLElement>("[data-part=your-step]")!;
  expect([slot.tagName, slot.dataset["point"]]).toEqual(["LI", "after implement"]);
  await userEvent.click(within(slot).getByRole("button", { name: "+ Your step after implement" }));
  expect(added).toEqual(["after implement"]);
  expect(getComputedStyle(slot).borderStyle).toBe("dashed");
});

test("a group's note says when its steps run, after its caption", () => {
  render(
    <StepCard.Group label="Take over" note="Runs only on a take-over">
      <StepCard.Slot>+ Your step</StepCard.Slot>
    </StepCard.Group>,
  );
  const group = screen.getByRole("group", { name: "Take over" });
  expect(group.querySelector("[data-part=group-note]")?.textContent).toBe("Runs only on a take-over");
});
