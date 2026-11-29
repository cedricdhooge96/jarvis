import { render, screen } from "@testing-library/react";
import { useState } from "react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { Segmented } from "./Segmented";

afterEach(unmountAll);

const OPTIONS = [
  { value: "follow", label: "Follow as its own" },
  { value: "mergeOnly", label: "Merge only" },
  { value: "showOnly", label: "Show only" },
] as const;

function Harness({ onChange }: { onChange: (value: string) => void }) {
  const [value, setValue] = useState<(typeof OPTIONS)[number]["value"]>("follow");
  return (
    <Segmented
      label="PRs the app did not open"
      value={value}
      options={OPTIONS}
      data-setting="otherPRs"
      onValueChange={(next) => {
        onChange(next);
        setValue(next);
      }}
    />
  );
}

test("it_checks_one_option_and_moves_with_arrow_keys", async () => {
  const changes: string[] = [];
  render(<Harness onChange={(value) => changes.push(value)} />);
  const group = screen.getByRole("radiogroup", { name: "PRs the app did not open" });
  expect(group.dataset["setting"]).toBe("otherPRs");
  const radios = screen.getAllByRole("radio");
  expect(radios.map((radio) => [radio.localName, radio.getAttribute("type"), radio.textContent, radio.getAttribute("aria-checked"), radio.tabIndex])).toEqual([
    ["button", "button", "✓ Follow as its own", "true", 0],
    ["button", "button", "Merge only", "false", -1],
    ["button", "button", "Show only", "false", -1],
  ]);

  await userEvent.click(radios[2]!);
  expect(changes).toEqual(["showOnly"]);
  expect(radios[2]!.getAttribute("aria-checked")).toBe("true");
  expect(document.activeElement).toBe(radios[2]);

  // Arrow keys move the check and the focus, wrapping at the ends.
  await userEvent.keyboard("{ArrowRight}");
  expect(changes).toEqual(["showOnly", "follow"]);
  expect(document.activeElement).toBe(radios[0]);
  await userEvent.keyboard("{ArrowLeft}");
  expect(changes.at(-1)).toBe("showOnly");
  await userEvent.keyboard("{ArrowUp}");
  expect(changes.at(-1)).toBe("mergeOnly");
  expect(document.activeElement).toBe(radios[1]);
  expect(radios.map((radio) => radio.tabIndex)).toEqual([-1, 0, -1]);
  // A press on the checked option changes nothing.
  await userEvent.click(radios[1]!);
  expect(changes).toHaveLength(4);
});

test("the checked option is in the accent on its tint, the others on no fill", () => {
  render(<Harness onChange={() => undefined} />);
  const [checked, other] = screen.getAllByRole("radio");
  const look = (radio: HTMLElement) => [getComputedStyle(radio).color, getComputedStyle(radio).backgroundColor, getComputedStyle(radio).borderTopColor];
  expect(look(checked!)).toEqual(["rgb(79, 216, 255)", "rgb(13, 42, 58)", "rgb(79, 216, 255)"]);
  expect(look(other!)).toEqual(["rgb(143, 166, 186)", "rgba(0, 0, 0, 0)", "rgb(30, 58, 82)"]);
});

test("a hidden label still names the group, with no caption in the page (a Settings row names it already)", () => {
  render(<Segmented label="Conflicts" labelLook="hidden" value="follow" options={OPTIONS} onValueChange={() => undefined} />);

  const group = screen.getByRole("radiogroup", { name: "Conflicts" });
  const caption = document.getElementById(group.getAttribute("aria-labelledby")!)!;
  expect(caption.textContent).toBe("Conflicts");
  expect(caption.getBoundingClientRect().width).toBeLessThanOrEqual(1);
});

test("a staged Segmented checks its option in gold on the gold tint", () => {
  render(<Segmented label="Conflicts" labelLook="hidden" tone="staged" value="mergeOnly" options={OPTIONS} onValueChange={() => undefined} />);
  const checked = screen.getByRole("radio", { checked: true });
  expect([getComputedStyle(checked).color, getComputedStyle(checked).borderTopColor]).toEqual(["rgb(242, 184, 75)", "rgb(242, 184, 75)"]);
});

test("the joined look (board 4.1's switch): the options edge to edge, the checked one filled in the accent with a ✓ its name leaves out", () => {
  render(<Segmented label="After rating" labelLook="hidden" look="joined" value="follow" options={OPTIONS} onValueChange={() => undefined} />);
  const [checked, other] = screen.getAllByRole("radio");
  const look = (radio: HTMLElement) => [getComputedStyle(radio).color, getComputedStyle(radio).backgroundColor, getComputedStyle(radio).borderTopColor];
  expect(look(checked!)).toEqual(["rgb(5, 9, 15)", "rgb(79, 216, 255)", "rgb(79, 216, 255)"]);
  expect(look(other!)).toEqual(["rgb(143, 166, 186)", "rgba(0, 0, 0, 0)", "rgb(30, 58, 82)"]);
  expect(checked!.textContent).toBe("Follow as its own ✓");
  expect(other!.textContent).toBe("Merge only");
  expect(screen.getByRole("radio", { name: "Follow as its own" })).toBe(checked);
  // Edge to edge: the next option starts where the checked one ends, its 1px border over it.
  expect(other!.getBoundingClientRect().left).toBeCloseTo(checked!.getBoundingClientRect().right - 1, 0);
  // In the body face, as the board, not the filter bar's mono capitals.
  expect(getComputedStyle(checked!).textTransform).toBe("none");
});

test("a disabled option takes no press and the arrow keys pass it by (user-flow P4 Task 14)", async () => {
  const changes: string[] = [];
  function Picks() {
    const [value, setValue] = useState("a");
    return (
      <Segmented
        label="Type"
        value={value}
        options={[
          { value: "a", label: "Command" },
          { value: "b", label: "Review", disabled: true },
          { value: "c", label: "Gate" },
        ]}
        onValueChange={(next) => {
          changes.push(next);
          setValue(next);
        }}
      />
    );
  }
  render(<Picks />);
  const review = screen.getByRole("radio", { name: "Review" });
  expect(review.hasAttribute("disabled")).toBe(true);
  await userEvent.click(screen.getByRole("radio", { name: "Command" }));
  await userEvent.keyboard("{ArrowRight}");
  expect(changes).toEqual(["c"]);
  expect(document.activeElement?.textContent).toBe("✓ Gate");
});

test("who decides: a checked Ask me is gold, a checked Automatic neutral (board 3.6, board 0.1)", () => {
  const options = [
    { value: "automatic", label: "Automatic", who: "auto" },
    { value: "askMe", label: "Ask me", who: "you" },
  ] as const;
  const { rerender } = render(<Segmented label="Who decides" value="askMe" options={options} onValueChange={() => undefined} />);
  const color = (name: string) => getComputedStyle(screen.getByRole("radio", { name })).color;
  expect(color("Ask me")).toBe("rgb(242, 184, 75)");
  rerender(<Segmented label="Who decides" value="automatic" options={options} onValueChange={() => undefined} />);
  expect(color("Automatic")).not.toBe("rgb(242, 184, 75)");
  expect(getComputedStyle(screen.getByRole("radio", { name: "Automatic" })).borderColor).not.toBe("rgb(79, 216, 255)");
});

test("the spaced look (Settings, Ruling R42): the checked option shows a ✓ before its words, which its name leaves out", () => {
  render(<Segmented label="Conflicts" labelLook="hidden" value="mergeOnly" options={OPTIONS} onValueChange={() => undefined} />);
  const checked = screen.getByRole("radio", { checked: true });
  const other = screen.getAllByRole("radio").find((radio) => radio !== checked)!;
  expect(checked.textContent).toBe("✓ Merge only");
  expect(other.textContent).not.toContain("✓");
  expect(screen.getByRole("radio", { name: "Merge only" })).toBe(checked);
});
