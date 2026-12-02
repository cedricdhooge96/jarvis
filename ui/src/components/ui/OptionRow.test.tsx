import { render, screen } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test, vi } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { OptionRow } from "./OptionRow";

afterEach(unmountAll);

test("OptionRow is a type=button row with its letter, the recommended tag, and the focus ring on keyboard focus", async () => {
  let pressed = 0;
  render(
    <form onSubmit={(event) => event.preventDefault()}>
      <OptionRow letter="A" recommended chosen={false} data-option="0" onClick={() => (pressed += 1)}>
        Ship it
      </OptionRow>
      <OptionRow letter="B" recommended={false} chosen>
        Wait
      </OptionRow>
    </form>,
  );
  const ship = screen.getByRole("button", { name: /Ship it/ });
  expect(ship.getAttribute("type")).toBe("button");
  expect(ship.dataset["option"]).toBe("0");
  // An option row answers when pressed; it is not a toggle.
  expect(ship.hasAttribute("aria-pressed")).toBe(false);
  expect(ship.textContent).toBe("AShip itRECOMMENDED");
  // `.opt.rec`: the gold border; `.opt.chosen` outranks it with cyan. Every letter is muted, the recommended one too
  // (`.opt .l`, final review 11).
  expect(getComputedStyle(ship).borderTopColor).toBe("rgb(242, 184, 75)");
  expect(getComputedStyle(ship.firstElementChild as HTMLElement).color).toBe("rgb(143, 166, 186)");
  const wait = screen.getByRole("button", { name: /Wait/ });
  expect(getComputedStyle(wait).borderTopColor).toBe("rgb(79, 216, 255)");
  expect(wait.textContent).toBe("BWait");

  await userEvent.tab();
  expect(ship.matches(":focus-visible")).toBe(true);
  expect(getComputedStyle(ship).outlineStyle).toBe("solid");
  await userEvent.keyboard("{Enter}");
  expect(pressed).toBe(1);

  // @ts-expect-error -- a caller passes no classes.
  void (<OptionRow letter="A" recommended={false} chosen={false} className="text-danger" />);
});

// Parity fix 8 (boards 6.2 and 6.5, `.opt`): a plain row on the card's own ground, a 1px edge, the letter, the words
// and RECOMMENDED in gold, the recommended row's edge gold; no radio circle. Its role still says it is one of a set.
test("OptionRow.Radio is the board's plain row: no circle, the card's ground, the letter and words centred", () => {
  render(
    <div style={{ width: "240px", background: "rgb(23, 19, 10)" }}>
      <OptionRow.Group aria-label="Where?" initial={0}>
        <OptionRow.Radio index={0} recommended chosen={false}>
          Keep
        </OptionRow.Radio>
        <OptionRow.Radio index={1} recommended={false} chosen={false}>
          Remove
        </OptionRow.Radio>
      </OptionRow.Group>
    </div>,
  );
  const [keep, remove] = screen.getAllByRole("radio") as HTMLElement[];
  expect(keep!.querySelector('[data-part="radio-dot"]')).toBeNull();
  expect(keep!.textContent).toBe("AKeepRECOMMENDED");
  const look = getComputedStyle(keep!);
  expect([look.backgroundColor, look.alignItems, look.borderTopWidth, look.borderTopColor]).toEqual(["rgba(0, 0, 0, 0)", "center", "1px", "rgb(242, 184, 75)"]);
  expect(getComputedStyle(remove!).borderTopColor).toBe("rgb(30, 58, 82)");
  expect(getComputedStyle(remove!).backgroundColor).toBe("rgba(0, 0, 0, 0)");
});

test("OptionRow.Group is a radio group of OptionRow.Radio rows: one tab stop, the arrows move it, a press chooses", async () => {
  const chosen: number[] = [];
  render(
    <OptionRow.Group aria-label="Who reviews?" initial={1}>
      {["octocat", "hubot", "monalisa"].map((name, index) => (
        <OptionRow.Radio key={name} index={index} recommended={index === 1} chosen={false} onClick={() => chosen.push(index)}>
          {name}
        </OptionRow.Radio>
      ))}
    </OptionRow.Group>,
  );
  expect(screen.getByRole("radiogroup", { name: "Who reviews?" })).toBeTruthy();
  const radios = screen.getAllByRole("radio");
  expect(radios.map((radio) => [radio.getAttribute("type"), radio.getAttribute("aria-checked"), radio.tabIndex])).toEqual([
    ["button", "false", -1],
    ["button", "false", 0],
    ["button", "false", -1],
  ]);
  // The letter is the place; the role says one of these is the answer.
  expect(radios.map((radio) => radio.textContent)).toEqual(["Aoctocat", "BhubotRECOMMENDED", "Cmonalisa"]);
  // A touch target at least 44px high.
  expect(radios.every((radio) => radio.getBoundingClientRect().height >= 44)).toBe(true);

  await userEvent.tab();
  expect(document.activeElement).toBe(radios[1]);
  await userEvent.keyboard("{ArrowDown}");
  expect(document.activeElement).toBe(radios[2]);
  await userEvent.keyboard("{ArrowRight}");
  expect(document.activeElement).toBe(radios[0]);
  expect(radios.map((radio) => radio.tabIndex)).toEqual([0, -1, -1]);
  expect(chosen).toEqual([]);
  await userEvent.keyboard(" ");
  expect(chosen).toEqual([0]);

  // @ts-expect-error -- a caller passes no classes.
  void (<OptionRow.Radio index={0} recommended={false} chosen={false} className="text-danger" />);
});

test("OptionRow.Radio outside an OptionRow.Group throws", () => {
  expect(() => render(<OptionRow.Radio index={0} recommended={false} chosen={false}>x</OptionRow.Radio>)).toThrow(/outside/);
});

test("OptionRow.Static is the read-only row of an answered card: not a button's look, the answer marked as such", () => {
  render(
    <>
      <OptionRow.Static letter="A" recommended chosen={false}>
        Ship it
      </OptionRow.Static>
      <OptionRow.Static letter="B" recommended={false} chosen>
        Wait
      </OptionRow.Static>
      <OptionRow letter="C" recommended={false} chosen={false}>
        Later
      </OptionRow>
    </>,
  );
  const other = screen.getByText("Ship it").parentElement as HTMLElement;
  const answer = screen.getByText("Wait").parentElement as HTMLElement;
  const button = screen.getByRole("button", { name: /Later/ });
  expect([other.tagName, answer.tagName]).toEqual(["DIV", "DIV"]);
  expect(screen.queryByRole("button", { name: /Ship it|Wait/ })).toBeNull();
  // The answer says so, in the accent; the rest are muted text on no field: nothing looks pressable.
  expect(answer.textContent).toBe("BWaitANSWER");
  expect(getComputedStyle(answer).borderTopColor).toBe("rgb(79, 216, 255)");
  expect(other.textContent).toBe("AShip it");
  expect(getComputedStyle(other).color).not.toBe(getComputedStyle(answer).color);
  for (const row of [other, answer]) {
    // (An open row is on the card's ground too since parity fix 8: the pointer and the dashed edge tell them apart.)
    expect(getComputedStyle(row).backgroundColor).toBe("rgba(0, 0, 0, 0)");
    expect(getComputedStyle(row).cursor).toBe("auto");
    expect(getComputedStyle(button).cursor).toBe("pointer");
  }
  expect(getComputedStyle(other).borderTopStyle).toBe("dashed");
});

test("OptionRow.Approach is an approach's name in bold over its muted note (board 5.7)", () => {
  render(
    <OptionRow letter="A" recommended chosen={false}>
      <OptionRow.Approach name="Stream the rows" note="Fast to build." />
    </OptionRow>,
  );
  const button = screen.getByRole("button");
  const name = button.querySelector<HTMLElement>("[data-part=approach-name]")!;
  const note = button.querySelector<HTMLElement>("[data-part=approach-note]")!;
  expect([name.textContent, note.textContent]).toEqual(["Stream the rows", "Fast to build."]);
  expect(Number(getComputedStyle(name).fontWeight)).toBeGreaterThanOrEqual(600);
  expect(getComputedStyle(note).color).toBe("rgb(143, 166, 186)");
  expect(button.textContent).toContain("RECOMMENDED");
});

// Issue #25: the recommended option says why. Its ? (`Help`, issues #6 and #61) sits at the end of the row's line, inside
// the card, and shows the reason over its evidence in a popover on a hover, a click, a tap or the keyboard.
test("OptionRow.Why puts a ? beside its row whose popover shows the reason and its evidence", async () => {
  render(
    <div style={{ width: "358px" }}>
      <OptionRow.Group aria-label="Which list?" initial={1}>
        <OptionRow.Radio index={0} recommended={false} chosen={false}>
          List B only
        </OptionRow.Radio>
        <OptionRow.Why why="List B already shows the name." evidence="src/lists.ts:77 finds the record by id">
          <OptionRow.Radio index={1} recommended chosen={false}>
            List A only
          </OptionRow.Radio>
        </OptionRow.Why>
      </OptionRow.Group>
    </div>,
  );
  const toggle = screen.getByRole("button", { name: "Help: the recommendation" });
  const help = document.querySelector<HTMLElement>("[data-part=help]")!;
  const [plain, recommended] = screen.getAllByRole("radio");
  expect(recommended!.tabIndex).toBe(0);
  expect(help.checkVisibility()).toBe(false);

  await userEvent.click(toggle);
  expect(help.checkVisibility()).toBe(true);
  expect([...help.children].map((line) => line.textContent)).toEqual(["List B already shows the name.", "src/lists.ts:77 finds the record by id"]);
  // The ? ends the row's line, a 44px target inside the card's width; the words float under the ?.
  const row = recommended!.getBoundingClientRect();
  const box = toggle.getBoundingClientRect();
  const outer = plain!.getBoundingClientRect();
  expect([box.width, box.height]).toEqual([44, 44]);
  expect(Math.abs(box.top + box.height / 2 - (row.top + row.height / 2))).toBeLessThan(1);
  expect(box.left).toBeGreaterThanOrEqual(row.right);
  expect(box.right).toBeLessThanOrEqual(outer.right);
  expect(help.getBoundingClientRect().top).toBeGreaterThanOrEqual(box.bottom);

  // The arrows still move between the radios, past the ?.
  recommended!.focus();
  await userEvent.keyboard("{ArrowUp}");
  expect(document.activeElement).toBe(plain);
  // A key's focus shows the words again; Escape closes them.
  toggle.focus();
  await vi.waitFor(() => expect(help.checkVisibility()).toBe(true));
  await userEvent.keyboard("{Escape}");
  expect(help.checkVisibility()).toBe(false);
});

test("OptionRow.Why with no evidence shows the reason alone", async () => {
  render(
    <OptionRow.Why why="Every child issue is closed." evidence={null}>
      <OptionRow letter="A" recommended chosen={false}>
        Yes
      </OptionRow>
    </OptionRow.Why>,
  );
  await userEvent.click(screen.getByRole("button", { name: "Help: the recommendation" }));
  const lines = [...document.querySelector<HTMLElement>("[data-part=help]")!.children];
  expect(lines.map((line) => line.textContent)).toEqual(["Every child issue is closed."]);
});
