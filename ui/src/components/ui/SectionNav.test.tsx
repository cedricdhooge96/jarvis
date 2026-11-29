import { render, screen, within } from "@testing-library/react";
import { useState } from "react";
import { page, userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import type { SectionId, SectionRow } from "../../model/settings/sections";
import { unmountAll } from "../test-support";
import { Dialog } from "./Dialog";
import { SectionLink, SectionNav, type SectionNavProps } from "./SectionNav";

afterEach(unmountAll);

const ACCENT = "rgb(79, 216, 255)";
const ON_FILL = "rgb(5, 9, 15)";
const DANGER = "rgb(255, 90, 102)";
const DANGER_TINT = "rgb(26, 13, 18)";
const ATTENTION = "rgb(242, 184, 75)";
const ATTENTION_TINT = "rgb(23, 19, 10)";
const SUCCESS = "rgb(91, 227, 154)";
const MUTED = "rgb(143, 166, 186)";
const EDGE = "rgb(30, 58, 82)";

const ROWS: readonly SectionRow[] = [
  { id: "hosts", group: "WORKSPACE", label: "Machines", state: "This machine · box unreachable", tone: "danger", mark: "down", staged: 0 },
  { id: "repositories", group: "WORKSPACE", label: "Repositories", state: "1 repository · 1 set here", tone: "plain", mark: null, staged: 0 },
  { id: "limits", group: "RUNNING", label: "Limits and usage", state: "2 agents · 8 ratings · 6 starts", tone: "plain", mark: "staged", staged: 1 },
  { id: "remote", group: "ACCESS", label: "Remote HUD", state: "on · 127.0.0.1:18765 · 2 devices", tone: "good", mark: "readOnly", staged: 0 },
  { id: "about", group: "APP", label: "About", state: "engine v0.4.0 · GitHub ok", tone: "plain", mark: null, staged: 0 },
  { id: "quit", group: "APP", label: "Quit", state: "running · closing does not quit", tone: "plain", mark: null, staged: 0 },
];

type Harness = Partial<Pick<SectionNavProps, "look">> & { opened?: string[]; typed?: string[]; current?: SectionId | null; changedCurrent?: boolean };

function Harness({ look = "rail", opened = [], typed = [], current = "repositories", changedCurrent = false }: Harness) {
  const [value, setValue] = useState("");
  return (
    <SectionNav
      look={look}
      rows={ROWS}
      current={current}
      onOpen={(id) => opened.push(id)}
      search={{
        value,
        onChange(next) {
          typed.push(next);
          setValue(next);
        },
      }}
      changed={{ count: 3, current: changedCurrent, onOpen: () => opened.push("changed") }}
    />
  );
}

async function at<T>(width: number, height: number, check: () => Promise<T> | T): Promise<T> {
  const size = [window.innerWidth, window.innerHeight] as const;
  try {
    await page.viewport(width, height);
    return await check();
  } finally {
    await page.viewport(...size);
  }
}

const rowOf = (id: string) => document.querySelector<HTMLButtonElement>(`[data-action=open-section][data-section=${id}]`)!;
const partOf = (row: Element, name: string) => row.querySelector<HTMLElement>(`[data-part=${name}]`)!;

test("the rail: a 300px nav on the panel with its right edge, the search, Changed from default and the groups' rows", async () => {
  const opened: string[] = [];
  const typed: string[] = [];
  await at(1440, 900, async () => {
    render(<Harness opened={opened} typed={typed} />);
    const nav = screen.getByRole("navigation", { name: "Settings sections" });
    expect(nav.dataset["part"]).toBe("settings-nav");
    const look = getComputedStyle(nav);
    expect([nav.offsetWidth, look.borderRightColor, look.borderRightWidth, look.backgroundColor]).toEqual([300, EDGE, "1px", "rgb(11, 22, 34)"]);

    // The labelled search field.
    const search = screen.getByRole("searchbox", { name: "Search" });
    expect([search.dataset["part"], search.getAttribute("placeholder")]).toEqual(["settings-search", "port, merge, machine…"]);
    await userEvent.type(search, "port");
    expect(typed.at(-1)).toBe("port");

    // Changed from default, bordered, its count in gold at its right.
    const changed = rowOf("changed");
    expect(changed.textContent).toBe("Changed from default3");
    expect(getComputedStyle(changed).borderTopColor).toBe(EDGE);
    expect(getComputedStyle(partOf(changed, "count")).color).toBe(ATTENTION);
    expect(changed.hasAttribute("aria-current")).toBe(false);
    await userEvent.click(changed);
    expect(opened).toEqual(["changed"]);

    // The groups in order, each a caption over its rows.
    const groups = within(nav).getAllByRole("list");
    expect(groups.map((list) => list.getAttribute("aria-label") ?? document.getElementById(list.getAttribute("aria-labelledby")!)?.textContent)).toEqual(["WORKSPACE", "RUNNING", "ACCESS", "APP"]);
    expect(within(groups[0]!).getAllByRole("button").map((row) => row.dataset["section"])).toEqual(["hosts", "repositories"]);

    // Each row two lines, 52px tall at least; the tags.
    for (const { id } of ROWS) {
      expect(rowOf(id).offsetHeight, id).toBeGreaterThanOrEqual(52);
    }
    expect(partOf(rowOf("limits"), "tag").textContent).toBe(" · 1 staged");
    expect(getComputedStyle(partOf(rowOf("limits"), "tag")).color).toBe(ATTENTION);
    // P5-R31: a machine that is down says MACHINE DOWN in red, never NEEDS YOU.
    expect(partOf(rowOf("hosts"), "tag").textContent).toBe(" · machine down");
    expect(getComputedStyle(partOf(rowOf("hosts"), "tag")).color).toBe(DANGER);
    expect(partOf(rowOf("remote"), "tag").textContent).toBe(" · read only");
    expect(getComputedStyle(partOf(rowOf("remote"), "tag")).color).toBe(MUTED);
    expect(rowOf("about").querySelector("[data-part=tag]")).toBeNull();

    // The state line: mono 12px, muted, green for good, red for danger.
    const state = partOf(rowOf("about"), "state");
    expect([state.textContent, getComputedStyle(state).fontSize, getComputedStyle(state).color]).toEqual(["engine v0.4.0 · GitHub ok", "12px", MUTED]);
    expect(getComputedStyle(partOf(rowOf("remote"), "state")).color).toBe(SUCCESS);
    expect(getComputedStyle(partOf(rowOf("hosts"), "state")).color).toBe(DANGER);

    // The edges: red for a row that needs you, gold for a staged one, none for the rest.
    expect(ROWS.map(({ id }) => getComputedStyle(rowOf(id)).borderLeftWidth)).toEqual(ROWS.map(() => "4px"));
    expect(getComputedStyle(rowOf("hosts")).borderLeftColor).toBe(DANGER);
    expect(getComputedStyle(rowOf("limits")).borderLeftColor).toBe(ATTENTION);
    expect(getComputedStyle(rowOf("about")).borderLeftColor).toBe("rgba(0, 0, 0, 0)");

    // The current row: aria-current, filled with the accent, every word on it dark.
    const current = rowOf("repositories");
    expect(ROWS.filter(({ id }) => rowOf(id).getAttribute("aria-current") === "true").map(({ id }) => id)).toEqual(["repositories"]);
    expect(getComputedStyle(current).backgroundColor).toBe(ACCENT);
    expect([getComputedStyle(partOf(current, "label")).color, getComputedStyle(partOf(current, "state")).color]).toEqual([ON_FILL, ON_FILL]);

    await userEvent.click(rowOf("hosts"));
    expect(opened).toEqual(["changed", "hosts"]);
  });
});

test("a current row that needs you keeps its tag dark on the accent, and Changed can be the current entry", async () => {
  await at(1440, 900, () => {
    render(<Harness current="hosts" changedCurrent />);
    expect(getComputedStyle(partOf(rowOf("hosts"), "tag")).color).toBe(ON_FILL);
    const changed = rowOf("changed");
    expect(changed.getAttribute("aria-current")).toBe("true");
    expect(getComputedStyle(changed).backgroundColor).toBe(ACCENT);
    expect(getComputedStyle(partOf(changed, "count")).color).toBe(ON_FILL);
  });
});

test("the list: the phone's first screen, the search beside a CHANGED chip, each row a bordered card of 60px with its arrow", async () => {
  const opened: string[] = [];
  await at(390, 844, async () => {
    render(<Harness look="list" opened={opened} current={null} />);
    const nav = screen.getByRole("navigation", { name: "Settings sections" });
    expect(nav.dataset["part"]).toBe("settings-nav");
    expect(nav.offsetWidth).toBe(390);
    const search = screen.getByRole("searchbox", { name: "Search" });
    const changed = rowOf("changed");
    expect(changed.textContent).toBe("Changed3");
    // Side by side on one line.
    expect(Math.abs(search.getBoundingClientRect().top - changed.getBoundingClientRect().top)).toBeLessThanOrEqual(1);
    expect(search.getBoundingClientRect().right).toBeLessThanOrEqual(changed.getBoundingClientRect().left);

    for (const { id } of ROWS) {
      const row = rowOf(id);
      expect(row.offsetHeight, id).toBeGreaterThanOrEqual(60);
      expect(row.hasAttribute("aria-current"), id).toBe(false);
      expect(row.querySelector("[data-part=arrow]")?.getAttribute("aria-hidden")).toBe("true");
      expect(getComputedStyle(partOf(row, "state")).fontSize).toBe("14px");
    }
    expect([getComputedStyle(rowOf("hosts")).borderTopColor, getComputedStyle(rowOf("hosts")).backgroundColor]).toEqual([DANGER, DANGER_TINT]);
    expect([getComputedStyle(rowOf("limits")).borderTopColor, getComputedStyle(rowOf("limits")).backgroundColor]).toEqual([ATTENTION, ATTENTION_TINT]);
    expect(getComputedStyle(rowOf("about")).borderTopColor).toBe(EDGE);

    // Every target 44px at least, and no page scroll sideways.
    for (const control of [search, ...within(nav).getAllByRole("button")]) {
      const box = control.getBoundingClientRect();
      expect(Math.min(box.width, box.height), control.textContent ?? "").toBeGreaterThanOrEqual(44);
    }
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(390);

    await userEvent.click(rowOf("about"));
    expect(opened).toEqual(["about"]);
  });
});

test("the rail at the phone's width keeps every target 44px tall", async () => {
  await at(390, 844, () => {
    render(<Harness />);
    for (const control of [screen.getByRole("searchbox", { name: "Search" }), ...screen.getAllByRole("button")]) {
      expect(control.getBoundingClientRect().height, control.textContent ?? "").toBeGreaterThanOrEqual(44);
    }
  });
});

test("Escape in the search field clears its text and stops there; in an empty field it goes on to the dialog", async () => {
  const typed: string[] = [];
  const asked: string[] = [];
  render(
    <Dialog open onClose={() => undefined} onCancel={() => (asked.push("asked"), false)} returnFocus={{ current: null }} size="page">
      <Dialog.Title>Settings</Dialog.Title>
      <Harness typed={typed} />
    </Dialog>,
  );
  const search = screen.getByRole("searchbox", { name: "Search" });
  await userEvent.type(search, "port");
  await userEvent.keyboard("{Escape}");
  expect([(search as HTMLInputElement).value, typed.at(-1), asked]).toEqual(["", "", []]);
  expect(document.activeElement).toBe(search);
  await userEvent.keyboard("{Escape}");
  expect(asked).toEqual(["asked"]);
});

test("a section link (Search's sections) is the list's card: the open-section button with its label, its state line and its arrow", async () => {
  const opened: string[] = [];
  await at(390, 844, async () => {
    render(<SectionLink row={ROWS[0]!} onOpen={(id) => opened.push(id)} />);
    const link = rowOf("hosts");
    expect(link.tagName).toBe("BUTTON");
    expect([partOf(link, "label").textContent, partOf(link, "state").textContent]).toEqual(["Machines", "This machine · box unreachable"]);
    expect(link.hasAttribute("aria-current")).toBe(false);
    expect(link.offsetHeight).toBeGreaterThanOrEqual(60);
    expect(getComputedStyle(link).borderTopColor).toBe(DANGER);
    expect(link.querySelector("[data-part=arrow]")?.getAttribute("aria-hidden")).toBe("true");
    await userEvent.click(link);
    expect(opened).toEqual(["hosts"]);
  });
});

test("Changed from default's count is muted at zero: nothing to look at", () => {
  render(<SectionNav look="rail" rows={ROWS} current={null} onOpen={() => undefined} search={{ value: "", onChange: () => undefined }} changed={{ count: 0, current: false, onOpen: () => undefined }} />);
  const count = document.querySelector<HTMLElement>("[data-section=changed] [data-part=count]")!;
  expect([count.textContent, getComputedStyle(count).color]).toEqual(["0", "rgb(143, 166, 186)"]);
});
