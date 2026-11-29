import { render, screen, within } from "@testing-library/react";
import { page, userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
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

// Board P1-T-B's `.srow` (align-items: flex-start): beside a tall control (Board words, Cherry-pick) the name, the
// chip and Reset sit at the row's top, level with the control's first line, not in its vertical middle.
test("place fill aligns the words, the aside and Reset to the top of a tall control", async () => {
  await at(1440, 900, () => {
    render(
      <SettingRow label="Board words" mark="" tone="set" place="fill" back="layer" onUseDefault={() => undefined} aside={<span data-testid="chip">DEFAULT</span>}>
        <input aria-label="First" />
        <input aria-label="Second" />
        <input aria-label="Third" />
        <input aria-label="Fourth" />
      </SettingRow>,
    );
    const row = screen.getByRole("group", { name: "Board words" });
    const control = partOf(row, "control").getBoundingClientRect();
    const tops = [
      row.querySelector<HTMLElement>("[data-part=label]")!.getBoundingClientRect().top,
      screen.getByTestId("chip").getBoundingClientRect().top,
      within(row).getByRole("button", { name: "Reset Board words" }).getBoundingClientRect().top,
    ];
    expect(control.height).toBeGreaterThan(80);
    expect(tops.map((top) => Math.round(top - control.top))).toEqual([0, 0, 0]);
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
