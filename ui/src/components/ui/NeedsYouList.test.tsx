import { render, screen } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test, vi } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { NeedsYouList } from "./NeedsYouList";

afterEach(unmountAll);

/** The colours of the tokens the rows wear (`index.css`): the question's gold, the plan's violet, the edge. */
const GOLD = "rgb(242, 184, 75)";
const VIOLET = "rgb(195, 155, 255)";

function list(onOpen = () => {}) {
  render(
    <NeedsYouList count={2}>
      <NeedsYouList.Row kind="plan" title="#102 Add CSV export to the orders list, with a very long title" data-question="q-plan" onClick={onOpen} />
      <NeedsYouList.Row kind="permission" title="#101 Add the export button" data-question="q-perm" />
    </NeedsYouList>,
  );
  return screen.getByRole("region", { name: "Needs you" });
}

test("its caption counts the cards, in the question's gold capitals", () => {
  list();
  const caption = screen.getByText("Needs you (2)");
  expect([getComputedStyle(caption).color, getComputedStyle(caption).textTransform]).toEqual([GOLD, "uppercase"]);
});

test("a row is its ask's word in a chip of its kind, then its title on one line, 44px high", () => {
  list();
  const row = document.querySelector<HTMLElement>("[data-question=q-plan]")!;
  const chip = row.querySelector<HTMLElement>("[data-part=ask-kind]")!;
  const title = row.querySelector<HTMLElement>("[data-part=ask-title]")!;
  expect(chip.textContent).toBe("PLAN");
  expect([getComputedStyle(chip).color, getComputedStyle(chip).borderTopColor]).toEqual([VIOLET, VIOLET]);
  expect([getComputedStyle(title).whiteSpace, getComputedStyle(title).textOverflow]).toEqual(["nowrap", "ellipsis"]);
  expect(row.getBoundingClientRect().height).toBeGreaterThanOrEqual(44);
});

test("each chip glows in its kind's colour, a permission's at the pulse's pace", () => {
  list();
  const glow = (id: string) => {
    const look = getComputedStyle(document.querySelector(`[data-question=${id}] [data-part=ask-kind]`)!);
    return [look.animationName, look.animationDuration];
  };
  expect(glow("q-plan")).toEqual(["card-glow", "2.4s"]);
  expect(glow("q-perm")).toEqual(["card-glow", "1.2s"]);
});

test("a row's press opens its card", async () => {
  const onOpen = vi.fn();
  list(onOpen);
  await userEvent.click(screen.getByRole("button", { name: /^PLAN/ }));
  expect(onOpen).toHaveBeenCalledOnce();
});
