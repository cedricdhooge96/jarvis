import { render, screen } from "@testing-library/react";
import { useState } from "react";
import { page, userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { Tabs, type TabOption } from "./Tabs";

afterEach(unmountAll);

const ACCENT = "rgb(79, 216, 255)";
const ACCENT_TINT = "rgb(13, 42, 58)";
const EDGE = "rgb(30, 58, 82)";
const MUTED = "rgb(143, 166, 186)";

const REPOS = ["acme/demo", "acme/api", "acme/web", "acme/docs", "acme/infra", "acme/mobile", "acme/design-system"];
const OPTIONS: readonly TabOption<string>[] = REPOS.map((repo) => ({ value: repo, label: repo, "data-repo-tab": repo }));

function Harness({ changes, options = OPTIONS }: { changes: string[]; options?: readonly TabOption<string>[] }) {
  const [value, setValue] = useState(options[0]!.value);
  return (
    <Tabs
      label="Repositories"
      value={value}
      options={options}
      data-part="repo-tabs"
      onValueChange={(next) => {
        changes.push(next);
        setValue(next);
      }}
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

test("a tablist of joined tabs: the selected one is the one tab stop, in the accent on its tint, and the arrow keys move it", async () => {
  const changes: string[] = [];
  await at(1440, 900, async () => {
    render(<Harness changes={changes} options={OPTIONS.slice(0, 3)} />);
    const list = screen.getByRole("tablist", { name: "Repositories" });
    expect(list.dataset["part"]).toBe("repo-tabs");
    const tabs = screen.getAllByRole("tab");
    expect(tabs.map((tab) => [tab.localName, tab.getAttribute("type"), tab.textContent, tab.getAttribute("aria-selected"), tab.tabIndex, tab.dataset["repoTab"]])).toEqual([
      ["button", "button", "acme/demo", "true", 0, "acme/demo"],
      ["button", "button", "acme/api", "false", -1, "acme/api"],
      ["button", "button", "acme/web", "false", -1, "acme/web"],
    ]);
    // Joined: each tab starts where the one before it ends, their edges one line.
    const [first, second] = tabs.map((tab) => tab.getBoundingClientRect());
    expect(second!.left).toBe(first!.right - 1);
    const selected = getComputedStyle(tabs[0]!);
    expect([selected.color, selected.backgroundColor, selected.borderTopColor]).toEqual([ACCENT, ACCENT_TINT, ACCENT]);
    const rest = getComputedStyle(tabs[1]!);
    expect([rest.color, rest.borderTopColor]).toEqual([MUTED, EDGE]);
    for (const tab of tabs) {
      expect(tab.offsetHeight).toBeGreaterThanOrEqual(44);
    }

    await userEvent.click(tabs[2]!);
    expect(changes).toEqual(["acme/web"]);
    expect(document.activeElement).toBe(tabs[2]);
    // The arrow keys move the selection and the focus, wrapping; Home and End go to the ends.
    await userEvent.keyboard("{ArrowRight}");
    expect([changes.at(-1), document.activeElement]).toEqual(["acme/demo", tabs[0]]);
    await userEvent.keyboard("{ArrowLeft}");
    expect(changes.at(-1)).toBe("acme/web");
    await userEvent.keyboard("{Home}");
    expect(changes.at(-1)).toBe("acme/demo");
    await userEvent.keyboard("{End}");
    expect([changes.at(-1), document.activeElement]).toEqual(["acme/web", tabs[2]]);
    expect(tabs.map((tab) => tab.tabIndex)).toEqual([-1, -1, 0]);
    // A press on the selected tab changes nothing.
    await userEvent.click(tabs[2]!);
    expect(changes).toHaveLength(5);
  });
});

test("seven tabs on the phone scroll sideways inside the list, and the page does not; the selected tab is scrolled into view", async () => {
  const changes: string[] = [];
  await at(390, 844, async () => {
    render(<Harness changes={changes} />);
    const list = screen.getByRole("tablist", { name: "Repositories" });
    expect(list.scrollWidth).toBeGreaterThan(list.clientWidth);
    expect(list.getBoundingClientRect().right).toBeLessThanOrEqual(390);
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(390);
    const tabs = screen.getAllByRole("tab");
    // One line: every tab on the first one's row, whole.
    expect(new Set(tabs.map((tab) => Math.round(tab.getBoundingClientRect().top))).size).toBe(1);
    for (const tab of tabs) {
      expect(tab.scrollWidth).toBeLessThanOrEqual(tab.clientWidth);
      expect(tab.offsetHeight).toBeGreaterThanOrEqual(44);
    }

    await userEvent.click(tabs[0]!);
    await userEvent.keyboard("{End}");
    expect(changes.at(-1)).toBe("acme/design-system");
    const last = tabs.at(-1)!.getBoundingClientRect();
    expect(last.right).toBeLessThanOrEqual(list.getBoundingClientRect().right + 1);
    expect(list.scrollLeft).toBeGreaterThan(0);
  });
});

test("flow wrap: seven tabs on the phone wrap onto rows inside the list, nothing scrolls sideways, each tab whole and 44px tall", async () => {
  await at(390, 844, async () => {
    render(<Tabs label="Files" flow="wrap" value={REPOS[0]!} options={OPTIONS} onValueChange={() => {}} />);
    const list = screen.getByRole("tablist", { name: "Files" });
    const tabs = screen.getAllByRole("tab");

    expect(list.scrollWidth).toBeLessThanOrEqual(list.clientWidth);
    expect(getComputedStyle(list).overflowX).toBe("visible");
    expect(new Set(tabs.map((tab) => Math.round(tab.getBoundingClientRect().top))).size).toBeGreaterThan(1);
    for (const tab of tabs) {
      expect(tab.getBoundingClientRect().right).toBeLessThanOrEqual(list.getBoundingClientRect().right + 0.5);
      expect(tab.offsetHeight).toBeGreaterThanOrEqual(44);
    }
  });
});

test("a value no tab holds (a repository that left) keeps the first tab the tab stop, so the keyboard still reaches the list", async () => {
  render(
    <>
      <button type="button">Before</button>
      <Tabs label="Repositories" value="acme/gone" options={OPTIONS.slice(0, 3)} onValueChange={() => undefined} />
    </>,
  );
  const tabs = screen.getAllByRole("tab");
  expect(tabs.map((tab) => [tab.tabIndex, tab.getAttribute("aria-selected")])).toEqual([
    [0, "false"],
    [-1, "false"],
    [-1, "false"],
  ]);
  screen.getByRole("button", { name: "Before" }).focus();
  await userEvent.keyboard("{Tab}");
  expect(document.activeElement).toBe(tabs[0]);
});

test("a tab selected by the caller is scrolled into the list's view, on the phone", async () => {
  await at(390, 844, () => {
    render(<Tabs label="Repositories" value="acme/design-system" options={OPTIONS} onValueChange={() => undefined} />);
    const list = screen.getByRole("tablist", { name: "Repositories" });
    const last = screen.getByRole("tab", { name: "acme/design-system" }).getBoundingClientRect();
    expect(last.right).toBeLessThanOrEqual(list.getBoundingClientRect().right + 1);
    expect(last.left).toBeGreaterThanOrEqual(list.getBoundingClientRect().left - 1);
    expect(list.scrollLeft).toBeGreaterThan(0);
    expect(document.documentElement.scrollLeft).toBe(0);
  });
});

test("a later tab is dim and disabled, its words say so, and the arrows pass over it (board P1-T-B)", async () => {
  const changes: string[] = [];
  const options: readonly TabOption<string>[] = [
    { value: "setup", label: "Setup" },
    { value: "machines", label: "Machines · later", later: true },
    { value: "flows", label: "Flows · later", later: true },
    { value: "models", label: "Models" },
  ];
  render(<Harness changes={changes} options={options} />);
  const later = screen.getByRole("tab", { name: "Machines · later" });

  expect([later.hasAttribute("disabled"), later.getAttribute("aria-selected"), later.tabIndex]).toEqual([true, "false", -1]);
  expect(getComputedStyle(later).color).not.toBe(MUTED);
  await userEvent.click(screen.getByRole("tab", { name: "Setup" }));
  await userEvent.keyboard("{ArrowRight}");
  expect(changes).toEqual(["models"]);
  expect(document.activeElement).toBe(screen.getByRole("tab", { name: "Models" }));
  await userEvent.keyboard("{ArrowLeft}");
  expect(changes).toEqual(["models", "setup"]);
});

test("look line (board 4.1): mono capitals on one rule, the selected tab in the accent over its 2px rule, each 44px tall", async () => {
  const changes: string[] = [];
  const options: readonly TabOption<string>[] = [
    { value: "links", label: "Paste links" },
    { value: "pick", label: "Pick issues" },
    { value: "describe", label: "Describe" },
  ];
  function Lined() {
    const [value, setValue] = useState("links");
    return (
      <Tabs
        label="Add work"
        look="line"
        value={value}
        options={options}
        onValueChange={(next) => {
          changes.push(next);
          setValue(next);
        }}
      />
    );
  }
  render(<Lined />);
  const list = screen.getByRole("tablist", { name: "Add work" });
  expect(getComputedStyle(list).borderBottomColor).toBe(EDGE);
  const selected = screen.getByRole("tab", { name: "Paste links" });
  const rest = screen.getByRole("tab", { name: "Pick issues" });
  expect(getComputedStyle(selected).textTransform).toBe("uppercase");
  expect([getComputedStyle(selected).color, getComputedStyle(selected).borderBottomColor, getComputedStyle(selected).borderBottomWidth]).toEqual([ACCENT, ACCENT, "2px"]);
  expect(getComputedStyle(selected).backgroundColor).toBe("rgba(0, 0, 0, 0)");
  expect(getComputedStyle(rest).color).toBe(MUTED);
  expect(selected.getBoundingClientRect().height).toBeGreaterThanOrEqual(44);
  await userEvent.click(rest);
  expect(changes).toEqual(["pick"]);
  expect(rest.getAttribute("aria-selected")).toBe("true");
});
