import { render, screen } from "@testing-library/react";
import { useState } from "react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { FilterBar, type FilterOption } from "./FilterBar";

afterEach(unmountAll);

const OPTIONS: readonly FilterOption<string>[] = [
  { value: "all", label: "All", tone: "live" },
  { value: "b1", label: "epic #40 · 4/9", tone: "live" },
  { value: "b3", label: "label docs · 2/2 · done", tone: "done" },
];

function Harness({ onChange }: { onChange: (value: string) => void }) {
  const [value, setValue] = useState("all");
  return (
    <FilterBar
      label="Show"
      value={value}
      options={OPTIONS}
      onValueChange={(next) => {
        onChange(next);
        setValue(next);
      }}
    />
  );
}

test("it_is_a_radio_group_named_by_its_caption_that_moves_with_arrow_keys", async () => {
  const changes: string[] = [];
  render(<Harness onChange={(value) => changes.push(value)} />);
  screen.getByRole("radiogroup", { name: "Show" });
  const radios = screen.getAllByRole("radio");
  expect(radios.map((radio) => [radio.textContent, radio.getAttribute("aria-checked"), radio.tabIndex])).toEqual([
    ["All", "true", 0],
    ["epic #40 · 4/9", "false", -1],
    ["label docs · 2/2 · done", "false", -1],
  ]);
  await userEvent.click(radios[1]!);
  expect(changes).toEqual(["b1"]);
  await userEvent.keyboard("{ArrowRight}");
  expect(changes.at(-1)).toBe("b3");
  expect(document.activeElement).toBe(radios[2]);
  await userEvent.keyboard("{ArrowRight}");
  expect(changes.at(-1)).toBe("all");
  // A press on the checked option changes nothing.
  await userEvent.click(radios[0]!);
  expect(changes).toEqual(["b1", "b3", "all"]);
});

test("the_checked_option_is_filled_and_a_done_one_is_green", async () => {
  render(<Harness onChange={() => undefined} />);
  const [all, live, done] = screen.getAllByRole("radio");
  const look = (element: HTMLElement) => {
    const style = getComputedStyle(element);
    return { color: style.color, background: style.backgroundColor, border: style.borderTopColor };
  };
  const root = getComputedStyle(document.documentElement);
  const rgb = (token: string) => {
    const probe = document.createElement("span");
    probe.style.color = root.getPropertyValue(token);
    document.body.append(probe);
    const value = getComputedStyle(probe).color;
    probe.remove();
    return value;
  };
  // Checked: the accent fill, its words on the fill.
  expect(look(all!).background).toBe(rgb("--color-accent"));
  expect(look(all!).color).toBe(rgb("--color-fg-on-fill"));
  // Unchecked: no fill, muted words.
  expect(look(live!).background).toBe("rgba(0, 0, 0, 0)");
  expect(look(live!).color).toBe(rgb("--color-fg-muted"));
  // Done: green words and border; checked, a green fill.
  expect(look(done!).color).toBe(rgb("--color-success"));
  expect(look(done!).border).toBe(rgb("--color-success"));
  await userEvent.click(done!);
  expect(look(done!).background).toBe(rgb("--color-success"));
});

// Board 5.1's phone: the options' short words, no counts; the name stays the whole label.
test("a_phone_shows_each_options_short_words", async () => {
  render(
    <FilterBar
      label="Show"
      value="all"
      options={[
        { value: "all", label: "All", tone: "live" },
        { value: "b2", label: "iteration 12 · 2/6", short: "iter 12", tone: "live" },
      ]}
      onValueChange={() => undefined}
    />,
  );
  const option = screen.getByRole("radio", { name: "iteration 12 · 2/6" });
  await atWindow(PHONE_WINDOW, () => expect(option.innerText).toBe("ITER 12"));
  await atWindow(DESKTOP_WINDOW, () => expect(option.innerText).toBe("ITERATION 12 · 2/6"));
  expect(screen.getByRole("radio", { name: "All" }).textContent).toBe("All");
});

// Issue #35: a batch's chip carries its cog, a button of its own beside the option (never a radio): it opens the
// batch's menu, while a press on the option still filters; it says whether the menu is open, shows a focus ring, and is
// 44px square on a phone.
test("an_options_action_is_its_own_button_beside_it", async () => {
  const pressed: string[] = [];
  const changes: string[] = [];
  function WithAction() {
    const [value, setValue] = useState("all");
    const [open, setOpen] = useState(false);
    return (
      <FilterBar
        label="Show"
        value={value}
        options={[
          { value: "all", label: "All", tone: "live" },
          {
            value: "b1",
            label: "epic #40 · 4/9",
            tone: "live",
            action: {
              label: "Settings of epic #40",
              icon: <svg aria-hidden="true" />,
              expanded: open,
              controls: "menu-b1",
              onPress: () => {
                pressed.push("b1");
                setOpen(!open);
              },
            },
          },
        ]}
        onValueChange={(next) => {
          changes.push(next);
          setValue(next);
        }}
      />
    );
  }
  render(<WithAction />);
  expect(screen.getAllByRole("radio")).toHaveLength(2);
  const cog = screen.getByRole("button", { name: "Settings of epic #40" });
  expect([cog.getAttribute("aria-expanded"), cog.getAttribute("aria-controls")]).toEqual(["false", "menu-b1"]);
  await userEvent.click(cog);
  expect([pressed, changes, cog.getAttribute("aria-expanded")]).toEqual([["b1"], [], "true"]);
  await userEvent.click(screen.getByRole("radio", { name: "epic #40 · 4/9" }));
  expect([pressed, changes]).toEqual([["b1"], ["b1"]]);
  // From the checked option, Tab reaches its cog, which shows the ring.
  await userEvent.keyboard("{Tab}");
  expect(document.activeElement).toBe(cog);
  expect(getComputedStyle(cog).outlineStyle).toBe("solid");
  await atWindow(PHONE_WINDOW, () => {
    const box = cog.getBoundingClientRect();
    expect([box.width >= 44, box.height >= 44]).toEqual([true, true]);
  });
});
