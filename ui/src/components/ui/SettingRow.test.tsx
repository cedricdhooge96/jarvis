import { render, screen, within } from "@testing-library/react";
import { page, userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, baselineOf, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { Segmented } from "./Segmented";
import { SettingRow } from "./SettingRow";
import { Switch } from "./Switch";

afterEach(unmountAll);

const ACCENT = "rgb(79, 216, 255)";
const ATTENTION = "rgb(242, 184, 75)";
const ATTENTION_TINT = "rgb(23, 19, 10)";
const MUTED = "rgb(143, 166, 186)";
const EDGE = "rgb(30, 58, 82)";

async function at<T>(width: number, height: number, check: () => Promise<T> | T): Promise<T> {
  const size = [window.innerWidth, window.innerHeight] as const;
  try {
    await page.viewport(width, height);
    return await check();
  } finally {
    await page.viewport(...size);
  }
}

const OPTIONS = [
  { value: "follow", label: "Follow as its own" },
  { value: "mergeOnly", label: "Merge only" },
  { value: "showOnly", label: "Show only" },
] as const;

function Rows({ onUseDefault = () => undefined }: { onUseDefault?: () => void }) {
  return (
    <>
      <SettingRow label="Agents at once" mark="default" tone="default" data-setting="agents">
        <Switch checked={false} label="On" onCheckedChange={() => undefined} />
      </SettingRow>
      <SettingRow label="Remote HUD" mark="set here" tone="set" crumb="REMOTE HUD" onUseDefault={onUseDefault} data-setting="remote">
        <Switch checked label="On" onCheckedChange={() => undefined} />
      </SettingRow>
      <SettingRow label="PRs the app did not open" mark="staged · was default" tone="staged" place="under" data-setting="otherPRs">
        <Segmented label="PRs the app did not open" value="follow" options={OPTIONS} onValueChange={() => undefined} />
      </SettingRow>
    </>
  );
}

const rowOf = (setting: string) => document.querySelector<HTMLElement>(`[data-setting=${setting}]`)!;
const partOf = (row: Element, name: string) => row.querySelector<HTMLElement>(`[data-part=${name}]`)!;

test("a setting row: 64px at least with its bottom edge, its label and mark on the left, the control on the right, named by its label", async () => {
  const used: string[] = [];
  await at(1440, 900, async () => {
    render(<Rows onUseDefault={() => used.push("remote")} />);
    const agents = rowOf("agents");
    expect(screen.getByRole("group", { name: "Agents at once" })).toBe(agents);
    const look = getComputedStyle(agents);
    expect(agents.offsetHeight).toBeGreaterThanOrEqual(64);
    expect([look.borderBottomColor, look.borderBottomWidth, look.borderTopWidth]).toEqual([EDGE, "1px", "0px"]);
    const label = partOf(agents, "label");
    expect([getComputedStyle(label).fontSize, getComputedStyle(label).fontWeight]).toEqual(["14px", "600"]);
    // The control on the right of the text, on the same line.
    const control = within(agents).getByRole("switch");
    expect(control.getBoundingClientRect().left).toBeGreaterThan(label.getBoundingClientRect().right);
    expect(control.getBoundingClientRect().right).toBeLessThanOrEqual(agents.getBoundingClientRect().right);
    expect(agents.querySelector("[data-part=crumb]")).toBeNull();
    expect(agents.querySelector("[data-action=use-default]")).toBeNull();

    // The mark line: mono 12px; muted for a default, the accent for a value set here.
    const mark = partOf(agents, "mark");
    expect([mark.textContent, getComputedStyle(mark).fontSize, getComputedStyle(mark).color]).toEqual(["default", "12px", MUTED]);
    expect(getComputedStyle(partOf(rowOf("remote"), "mark")).color).toBe(ACCENT);

    // A crumb above the label; Use default before the control.
    const crumb = partOf(rowOf("remote"), "crumb");
    expect([crumb.textContent, getComputedStyle(crumb).fontSize]).toEqual(["REMOTE HUD", "12px"]);
    const useDefault = within(rowOf("remote")).getByRole("button", { name: "Use default for Remote HUD" });
    expect([useDefault.dataset["action"], useDefault.textContent]).toEqual(["use-default", "Use default"]);
    expect(useDefault.getBoundingClientRect().right).toBeLessThanOrEqual(within(rowOf("remote")).getByRole("switch").getBoundingClientRect().left);
    await userEvent.click(useDefault);
    expect(used).toEqual(["remote"]);
  });
});

test("a staged row is tinted gold with its gold mark, the staged-mark hook on it; place under puts the control under the text, the row's width", async () => {
  await at(1440, 900, () => {
    render(<Rows />);
    const row = rowOf("otherPRs");
    expect(getComputedStyle(row).backgroundColor).toBe(ATTENTION_TINT);
    const mark = row.querySelector<HTMLElement>("[data-part=staged-mark]")!;
    expect([mark.textContent, getComputedStyle(mark).color]).toEqual(["staged · was default", ATTENTION]);
    expect(rowOf("agents").querySelector("[data-part=staged-mark]")).toBeNull();
    const group = within(row).getByRole("radiogroup");
    const slot = partOf(row, "control");
    expect(group.getBoundingClientRect().top).toBeGreaterThan(mark.getBoundingClientRect().bottom);
    const inner = row.getBoundingClientRect().width - Number.parseFloat(getComputedStyle(row).paddingLeft) - Number.parseFloat(getComputedStyle(row).paddingRight);
    expect(slot.getBoundingClientRect().width).toBe(inner);
  });
});

test("on the phone a control that does not fit goes under the text, with no page scroll sideways, and every target is 44px", async () => {
  await at(390, 844, () => {
    render(
      <>
        <Rows onUseDefault={() => undefined} />
        <SettingRow label="Conflicts" mark="set here" tone="set" onUseDefault={() => undefined} data-setting="conflict">
          <Segmented label="Conflicts" value="follow" options={OPTIONS} onValueChange={() => undefined} />
        </SettingRow>
      </>,
    );
    const row = rowOf("conflict");
    expect(within(row).getByRole("radiogroup").getBoundingClientRect().top).toBeGreaterThan(partOf(row, "mark").getBoundingClientRect().bottom);
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(390);
    for (const button of screen.getAllByRole("button")) {
      expect(button.getBoundingClientRect().height, button.textContent ?? "").toBeGreaterThanOrEqual(44);
    }
  });
});

test("a link row (Changed and Search): the row's words are one button with its arrow, Use default a button beside it", async () => {
  const pressed: string[] = [];
  await at(1440, 900, async () => {
    render(
      <SettingRow
        label="Conflicts"
        mark="set here → default"
        tone="staged"
        crumb="REPOSITORIES › acme/demo"
        onOpen={() => pressed.push("open")}
        onUseDefault={() => pressed.push("default")}
        data-setting="conflict"
      />,
    );
    const row = rowOf("conflict");
    expect(row.querySelector("[role=group]")).toBeNull();
    const link = within(row).getByRole("button", { name: "REPOSITORIES › acme/demo Conflicts set here → default" });
    expect(row.offsetHeight).toBeGreaterThanOrEqual(64);
    expect(link.querySelector("button")).toBeNull();
    // An edge that shows only when pressed (the tint alone is too dark to show the press).
    expect([getComputedStyle(link).borderTopWidth, getComputedStyle(link).borderTopColor]).toEqual(["1px", "rgba(0, 0, 0, 0)"]);
    expect(link.querySelector("[data-part=arrow]")?.getAttribute("aria-hidden")).toBe("true");
    expect(link.querySelector("[data-part=staged-mark]")?.textContent).toBe("set here → default");
    await userEvent.click(link);
    await userEvent.click(within(row).getByRole("button", { name: "Use default for Conflicts" }));
    expect(pressed).toEqual(["open", "default"]);
  });
});

test("a control row its caller makes focusable (tabIndex -1: Changed and Search focus it) shows the focus ring when focused from the keyboard", async () => {
  await at(1440, 900, async () => {
    render(
      <SettingRow label="Agents at once" mark="default" tone="default" tabIndex={-1} data-setting="agents">
        <Switch checked={false} label="On" onCheckedChange={() => undefined} />
      </SettingRow>,
    );
    const row = rowOf("agents");
    await userEvent.keyboard("{Tab}");
    row.focus();
    expect(document.activeElement).toBe(row);
    // The library's inset ring, not the browser's own.
    expect([getComputedStyle(row).outlineStyle, getComputedStyle(row).outlineOffset]).toEqual(["solid", "-2px"]);
  });
});

test("a landed control row carries data-landed and the accent's inset edge; a row not landed has neither", () => {
  render(
    <>
      <SettingRow label="Agents at once" mark="default" tone="default" landed data-setting="agents">
        <Switch checked={false} label="On" onCheckedChange={() => undefined} />
      </SettingRow>
      <SettingRow label="Remote HUD" mark="default" tone="default" data-setting="remote">
        <Switch checked={false} label="On" onCheckedChange={() => undefined} />
      </SettingRow>
    </>,
  );
  const look = (setting: string) => [rowOf(setting).hasAttribute("data-landed"), getComputedStyle(rowOf(setting)).outlineStyle, getComputedStyle(rowOf(setting)).outlineColor];

  expect([look("agents"), look("remote")]).toEqual([
    [true, "solid", ACCENT],
    [false, "none", look("remote")[2]],
  ]);
});

test("a row's hint is inside the row, under its control, so it reads as this row's", () => {
  render(
    <SettingRow label="Max ratings" mark="this run" tone="default" hint={<span data-testid="hint">4 used</span>}>
      <input aria-label="Max ratings" />
    </SettingRow>,
  );
  const row = screen.getByRole("group", { name: "Max ratings" });
  const hint = screen.getByTestId("hint");
  expect(row.contains(hint)).toBe(true);
  expect(hint.getBoundingClientRect().top).toBeGreaterThanOrEqual(screen.getByRole("textbox").getBoundingClientRect().bottom);
});

test("on the phone a link row's Use default goes under its arrow, so a finger never meets both", async () => {
  render(<SettingRow label="Conflicts" crumb="REPOSITORIES › acme/demo" mark="set here" tone="set" onOpen={() => undefined} onUseDefault={() => undefined} />);
  const arrow = document.querySelector<HTMLElement>("[data-part=arrow]")!;
  const useDefault = screen.getByRole("button", { name: "Use default for Conflicts" });
  await atWindow(PHONE_WINDOW, () => {
    expect(useDefault.getBoundingClientRect().top).toBeGreaterThanOrEqual(arrow.getBoundingClientRect().bottom);
    // At the house's spacing under the words, a 44px target (S-i).
    const words = document.querySelector<HTMLElement>("[data-part=mark]")!.getBoundingClientRect();
    const text = useDefault.getBoundingClientRect();
    expect(text.height).toBeGreaterThanOrEqual(44);
    expect(text.top + (text.height - 16) / 2 - words.bottom).toBeLessThanOrEqual(24);
  });
  await atWindow(DESKTOP_WINDOW, () => expect(useDefault.getBoundingClientRect().left).toBeGreaterThan(arrow.getBoundingClientRect().right));
});

test("a row's source mark reads in capitals, as a lead names it (SET HERE), its words bare in the page (S-g)", () => {
  render(
    <SettingRow label="Conflicts" mark="set here" tone="set">
      <input aria-label="Conflicts" />
    </SettingRow>,
  );
  const mark = document.querySelector<HTMLElement>("[data-part=mark]")!;
  expect([mark.textContent, getComputedStyle(mark).textTransform]).toEqual(["set here", "uppercase"]);
});

// Issue #5: beside a field the name, the field's first line of text, the chip, Reset and a line's Remove share one
// baseline (board P1-T-B's `.srow` set them at the row's top, which left the field's text 20px under its name).
test("place fill sets the words, the control's first line, the aside, Reset and a line's action on one baseline", async () => {
  await at(1440, 900, () => {
    render(
      <SettingRow label="Checks" mark="" tone="set" place="fill" back="layer" onUseDefault={() => undefined} aside={<span data-testid="chip">FOUND · PACKAGE.JSON</span>}>
        <SettingRow.Lines>
          <SettingRow.Line action={<button type="button">Remove</button>}>
            <input aria-label="Check 1" className="min-h-12 border px-3 py-2.5 font-mono text-base" defaultValue="pnpm lint" />
          </SettingRow.Line>
          <SettingRow.Line action={<button type="button">Remove</button>}>
            <input aria-label="Check 2" className="min-h-12 border px-3 py-2.5 font-mono text-base" defaultValue="pnpm test" />
          </SettingRow.Line>
        </SettingRow.Lines>
      </SettingRow>,
    );
    const row = screen.getByRole("group", { name: "Checks" });
    const field = baselineOf(screen.getByRole("textbox", { name: "Check 1" }));
    const parts = {
      label: baselineOf(row.querySelector("[data-part=label]")!),
      chip: baselineOf(screen.getByTestId("chip")),
      reset: baselineOf(within(row).getByRole("button", { name: "Reset Checks" })),
      remove: baselineOf(within(row).getAllByRole("button", { name: "Remove" })[0]!),
    };
    expect(Object.fromEntries(Object.entries(parts).map(([part, y]) => [part, Math.abs(y - field) <= 1]))).toEqual({ label: true, chip: true, reset: true, remove: true });
  });
});

// Issue #5: a card's rows (`SettingRow.Grid`) share their columns, so a wider chip or a Reset in one row does not end
// its field earlier than the others'; a line's action (Remove) has a column of its own, so its field ends there too.
test("the fill rows of one Grid end their fields at one right edge, whatever their aside, Reset and line actions", async () => {
  await at(1440, 900, () => {
    // In 1440's Settings main, beside the rail: one row a line (two from 80rem, issue #60).
    render(
      <div style={{ width: 1100 }}>
        <SettingRow.Grid>
          <SettingRow label="Install" mark="" tone="default" place="fill" aside={<span>DEFAULT</span>}>
            <input aria-label="Install" />
          </SettingRow>
          <SettingRow label="Checks" mark="staged" tone="staged" place="fill" back="layer" onUseDefault={() => undefined} aside={<span>FOUND · PACKAGE.JSON</span>}>
            <SettingRow.Lines>
              <SettingRow.Line action={<button type="button">Remove</button>}>
                <input aria-label="Check 1" />
              </SettingRow.Line>
            </SettingRow.Lines>
          </SettingRow>
          <SettingRow label="PR template" mark="" tone="default" place="fill" aside={<span>PROPOSED</span>}>
            <input aria-label="PR template" />
          </SettingRow>
        </SettingRow.Grid>
      </div>,
    );
    const right = (name: string) => Math.round(screen.getByRole("textbox", { name }).getBoundingClientRect().right);
    const left = (name: string) => Math.round(screen.getByRole("textbox", { name }).getBoundingClientRect().left);
    expect([right("Install"), right("Check 1")]).toEqual([right("PR template"), right("PR template")]);
    expect([left("Install"), left("Check 1")]).toEqual([left("PR template"), left("PR template")]);
    // The chips start on one line too, the widest one's width the column's.
    const chips = [...document.querySelectorAll<HTMLElement>("[data-part=aside]")].map((aside) => Math.round(aside.getBoundingClientRect().left));
    expect(new Set(chips).size).toBe(1);
  });
});

// Issue #60: a card of rows uses an ultra-wide window: from the container's 7xl (80rem) its rows sit two a line, each
// half on the card's five columns, so no field runs 2000px long; a note or a link still takes the card's width.
test("a Grid at least 80rem wide lays its rows out two a line, each half on its own columns; a note takes the whole width", () => {
  const card = (width: number) => {
    render(
      <div style={{ width }}>
        <SettingRow.Grid>
          {["Install", "Checks", "Dev server", "PR template"].map((label) => (
            <SettingRow key={label} label={label} mark="" tone="default" place="fill" aside={<span>DEFAULT</span>}>
              <input aria-label={label} />
            </SettingRow>
          ))}
          <p data-testid="note">A change applies at the next poll.</p>
        </SettingRow.Grid>
      </div>,
    );
    const box = (name: string) => screen.getByRole("textbox", { name }).getBoundingClientRect();
    const shape = {
      // Install and Checks share a line; Dev server starts the next one under Install, PR template under Checks.
      sideBySide: Math.round(box("Install").top) === Math.round(box("Checks").top) && box("Checks").left > box("Install").right,
      secondLine: Math.round(box("Dev server").top) === Math.round(box("PR template").top) && Math.round(box("Dev server").left) === Math.round(box("Install").left),
      note: Math.round(screen.getByTestId("note").getBoundingClientRect().width),
    };
    unmountAll();
    return shape;
  };

  expect(card(2200)).toEqual({ sideBySide: true, secondLine: true, note: 2200 });
  // Narrower than 80rem (1440's content), one row a line, as before.
  expect(card(1100)).toEqual({ sideBySide: false, secondLine: false, note: 1100 });
});

// Board P1-T-B on a phone: the control goes under the name, its chip and Reset on the line under it, Reset at its end.
test("on the phone a fill row puts its control under its name, then its chip and Reset on one line", async () => {
  await at(390, 844, () => {
    render(
      <SettingRow.Grid>
        <SettingRow label="Checks" mark="staged" tone="staged" place="fill" back="layer" onUseDefault={() => undefined} aside={<span data-testid="chip">FOUND · PACKAGE.JSON</span>}>
          <input aria-label="Check 1" />
        </SettingRow>
      </SettingRow.Grid>,
    );
    const row = screen.getByRole("group", { name: "Checks" });
    const mark = partOf(row, "staged-mark").getBoundingClientRect();
    const field = screen.getByRole("textbox", { name: "Check 1" }).getBoundingClientRect();
    const chip = screen.getByTestId("chip").getBoundingClientRect();
    const reset = within(row).getByRole("button", { name: "Reset Checks" });
    expect(field.top).toBeGreaterThanOrEqual(mark.bottom);
    expect(chip.top).toBeGreaterThanOrEqual(field.bottom);
    expect(Math.abs(baselineOf(reset) - baselineOf(screen.getByTestId("chip")))).toBeLessThanOrEqual(1);
    expect(Math.round(row.getBoundingClientRect().right - Number.parseFloat(getComputedStyle(row).paddingRight) - reset.getBoundingClientRect().right)).toBe(0);
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(390);
  });
});

test("place fill gives the control the rest of the words' line at the wide breakpoint, its aside after it at the line's end; Reset goes back one layer", async () => {
  const onReset = () => undefined;
  await at(1440, 900, () => {
    render(
      <SettingRow label="Install" mark="" tone="set" place="fill" back="layer" onUseDefault={onReset} aside={<span data-testid="chip">SET HERE</span>}>
        <input aria-label="Install" />
      </SettingRow>,
    );
    const row = screen.getByRole("group", { name: "Install" });
    const words = row.querySelector<HTMLElement>("[data-part=label]")!.getBoundingClientRect();
    const control = partOf(row, "control").getBoundingClientRect();
    const chip = screen.getByTestId("chip").getBoundingClientRect();
    // One line: the words, the field wider than them, then the chip at the end.
    expect(control.top).toBeLessThan(words.bottom);
    expect(control.width).toBeGreaterThan(words.width);
    expect(chip.left).toBeGreaterThanOrEqual(control.right);
    // Reset follows the chip at the line's end, so the controls of a section's rows start on one line.
    const reset = within(row).getByRole("button", { name: "Reset Install" });
    expect([reset.textContent, reset.dataset["action"]]).toEqual(["Reset", "reset"]);
    expect(reset.getBoundingClientRect().left).toBeGreaterThanOrEqual(chip.right);
    expect(row.getBoundingClientRect().right - reset.getBoundingClientRect().right).toBeLessThanOrEqual(Number.parseFloat(getComputedStyle(row).paddingRight) + 1);
    // The words keep their 12rem: a field starts 12rem and the row's gap after the row's padding.
    expect(Math.round(control.left - row.getBoundingClientRect().left)).toBe(12 + 192 + 16);
  });
});

// Issue #6: a row's help is a ? beside its name; issue #61: its words show at once in a popover, over the page, and
// the row keeps its height.
test("a row's help: Help: <label> beside the name, its words in a popover over the row once pressed; the row does not grow", async () => {
  await at(1440, 900, async () => {
    render(
      <SettingRow.Grid>
        <SettingRow label="Parts" mark="" tone="default" place="fill" aside={<span>DEFAULT</span>} help="A folder of a monorepo with checks of its own.">
          <input aria-label="Parts" />
        </SettingRow>
      </SettingRow.Grid>,
    );
    const row = screen.getByRole("group", { name: "Parts" });
    const toggle = within(row).getByRole("button", { name: "Help: Parts" });
    const label = row.querySelector<HTMLElement>("[data-part=label]")!.getBoundingClientRect();
    // On the name's line, after it.
    expect(toggle.getBoundingClientRect().left).toBeGreaterThanOrEqual(label.right);
    expect(Math.abs(toggle.getBoundingClientRect().top + toggle.getBoundingClientRect().height / 2 - (label.top + label.height / 2))).toBeLessThanOrEqual(2);
    const text = row.querySelector<HTMLElement>("[data-part=help]")!;
    expect(text.checkVisibility()).toBe(false);
    expect(toggle.getAttribute("aria-describedby")).toBe(text.id);
    const height = row.getBoundingClientRect().height;

    await userEvent.click(toggle);
    expect(text.matches(":popover-open")).toBe(true);
    expect(text.textContent).toBe("A folder of a monorepo with checks of its own.");
    expect(text.getBoundingClientRect().top).toBeGreaterThanOrEqual(toggle.getBoundingClientRect().bottom);
    expect(row.getBoundingClientRect().height).toBe(height);
  });
});

test("a row with no help has no ?", () => {
  render(<Rows />);
  expect(screen.queryByRole("button", { name: /^Help:/ })).toBeNull();
});
