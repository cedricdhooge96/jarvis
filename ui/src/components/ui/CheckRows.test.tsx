import { render, screen, within } from "@testing-library/react";
import { page } from "vitest/browser";
import { afterEach, expect, test, vi } from "vitest";
import "../../index.css";
import type { CheckRow } from "../../model/mergeCard";
import { unmountAll } from "../test-support";
import { CheckRows } from "./CheckRows";

afterEach(unmountAll);

const GREEN = "rgb(91, 227, 154)";
const GOLD = "rgb(242, 184, 75)";
const CYAN = "rgb(79, 216, 255)";
const MUTED = "rgb(143, 166, 186)";
const RED = "rgb(255, 90, 102)";
const TEXT = "rgb(220, 234, 245)";

const ROWS: CheckRow[] = [
  { mark: "ok", label: "Conflicts", value: "none" },
  { mark: "warn", label: "Review", value: "none required in this repository" },
  { mark: "run", label: "Checks", value: "3 of 12 run" },
  { mark: "wait", label: "Review", value: "waits for reviewer-a" },
  { mark: "off", label: "Deploy", value: "not in this repository" },
  { mark: "bad", label: "Manual QA", value: "failed in round 2" },
];

/** Each row's sign, its hidden word and the sign's colour. */
function marks() {
  return screen.getAllByRole("listitem").map((row) => {
    const mark = row.querySelector<HTMLElement>("[data-mark]")!;
    return { sign: mark.querySelector("[aria-hidden=true]")?.textContent, word: mark.querySelector(".sr-only")?.textContent, colour: getComputedStyle(mark).color };
  });
}

test("each mark shows its sign in its colour, and says its word to assistive technology", () => {
  render(<CheckRows rows={ROWS} ground="merge" />);

  expect(marks()).toEqual([
    { sign: "✓", word: "passes", colour: GREEN },
    { sign: "!", word: "check this", colour: GOLD },
    { sign: "◌", word: "runs", colour: CYAN },
    { sign: "…", word: "waits", colour: MUTED },
    { sign: "–", word: "off", colour: MUTED },
    { sign: "✗", word: "fails", colour: RED },
  ]);
});

test("the label is mono capitals in the text colour at one width, and a warn row's value is in the attention colour", () => {
  render(<CheckRows rows={ROWS} ground="merge" />);
  const [ok, warn] = screen.getAllByRole("listitem");
  const label = getComputedStyle(within(ok!).getByText("Conflicts"));
  const otherLabel = within(warn!).getByText("Review");

  expect([label.fontFamily.includes("Share Tech Mono"), label.textTransform, label.color]).toEqual([true, "uppercase", TEXT]);
  expect(within(ok!).getByText("Conflicts").getBoundingClientRect().width).toBe(otherLabel.getBoundingClientRect().width);
  expect(getComputedStyle(within(ok!).getByText("none")).color).toBe(TEXT);
  expect(getComputedStyle(within(warn!).getByText("none required in this repository")).color).toBe(GOLD);
  expect(getComputedStyle(screen.getByText("failed in round 2")).color).toBe(RED);
});

test("a 1px rule above each row: the merge edge on the merge card, the edge on a panel", () => {
  const { unmount } = render(<CheckRows rows={ROWS.slice(0, 2)} ground="merge" />);
  const rule = () => screen.getAllByRole("listitem").map((row) => `${getComputedStyle(row).borderTopWidth} ${getComputedStyle(row).borderTopColor}`);

  expect(rule()).toEqual(["1px rgb(29, 68, 48)", "1px rgb(29, 68, 48)"]);
  unmount();

  render(<CheckRows rows={ROWS.slice(0, 2)} ground="panel" />);
  expect(rule()).toEqual(["1px rgb(30, 58, 82)", "1px rgb(30, 58, 82)"]);
});

test("two rows with one label both show, with no key clash", () => {
  const errors = vi.spyOn(console, "error").mockImplementation(() => {});
  try {
    render(<CheckRows rows={ROWS} ground="panel" />);

    expect(screen.getAllByText("Review")).toHaveLength(2);
    expect(errors.mock.calls.map((call) => String(call[0])).filter((text) => text.includes("same key"))).toEqual([]);
  } finally {
    errors.mockRestore();
  }
});

test("on a panel the label is muted (board 6.4); an off row's value is muted on either ground", () => {
  const { unmount } = render(<CheckRows rows={ROWS} ground="panel" />);
  expect(getComputedStyle(screen.getByText("Conflicts")).color).toBe(MUTED);
  expect(getComputedStyle(screen.getByText("none")).color).toBe(TEXT);
  expect(getComputedStyle(screen.getByText("not in this repository")).color).toBe(MUTED);
  unmount();

  render(<CheckRows rows={ROWS} ground="merge" />);
  expect(getComputedStyle(screen.getByText("Conflicts")).color).toBe(TEXT);
  expect(getComputedStyle(screen.getByText("not in this repository")).color).toBe(MUTED);
});

test("a value wraps at its words, never inside one (parity fix 3: \"defaul/t\")", () => {
  render(
    <div style={{ width: "220px" }}>
      <CheckRows rows={[{ mark: "ok", label: "Conflicts", value: "none with the default branch" }]} ground="panel" />
    </div>,
  );
  const value = screen.getByText("none with the default branch");
  expect(getComputedStyle(value).overflowWrap).toBe("break-word");
  const text = value.firstChild!;
  const start = value.textContent!.indexOf("default");
  const range = document.createRange();
  range.setStart(text, start);
  range.setEnd(text, start + "default".length);
  expect(range.getClientRects()).toHaveLength(1);
});

/** The PR view's lines as `fit` lays them out in a container of `width` px, at a desktop window. */
async function fitAt(width: number, check: (rows: HTMLElement[]) => void) {
  render(
    <div style={{ containerType: "inline-size", width }}>
      <CheckRows rows={ROWS.slice(0, 4)} ground="panel" layout="fit" />
    </div>,
  );
  const size = [window.innerWidth, window.innerHeight] as const;
  try {
    await page.viewport(1440, 900);
    check(screen.getAllByRole("listitem"));
  } finally {
    await page.viewport(...size);
  }
}

/** A row's parts: the mark, the label and the value, each a direct child. */
const partsOf = (row: HTMLElement) => [...row.children].map((part) => part.getBoundingClientRect());

test("fit puts each label above its value in a container narrower than 440px: 34px rows, 12px over 14px text (Ruling 2-R32)", async () => {
  await fitAt(300, (rows) => {
    for (const row of rows) {
      const [mark, label, value] = partsOf(row);
      expect(value!.top, row.textContent ?? "").toBeGreaterThanOrEqual(label!.bottom);
      expect(value!.left).toBe(label!.left);
      expect(label!.left).toBeGreaterThanOrEqual(mark!.right);
      expect(row.getBoundingClientRect().height, row.textContent ?? "").toBe(34);
      const [labelFont, valueFont] = [row.children[1]!, row.children[2]!].map((part) => getComputedStyle(part).fontSize);
      expect([labelFont, valueFont]).toEqual(["12px", "14px"]);
    }
  });
});

test("fit lets a value too long for its line wrap at its words, and the row grows: nothing clipped", async () => {
  await fitAt(160, (rows) => {
    const long = rows[1]!;
    const value = long.children[2] as HTMLElement;
    expect(long.getBoundingClientRect().height).toBeGreaterThan(34);
    expect(value.scrollWidth).toBeLessThanOrEqual(value.clientWidth);
  });
});

test("fit keeps the label beside its value from 440px, as the default layout does", async () => {
  await fitAt(440, (rows) => {
    for (const row of rows) {
      const [, label, value] = partsOf(row);
      expect(value!.left, row.textContent ?? "").toBeGreaterThanOrEqual(label!.right);
    }
  });
});

test("fit keeps the label beside its value on a phone, whatever the container's width", async () => {
  render(
    <div style={{ containerType: "inline-size", width: 300 }}>
      <CheckRows rows={ROWS.slice(0, 1)} ground="panel" layout="fit" />
    </div>,
  );
  const size = [window.innerWidth, window.innerHeight] as const;
  try {
    await page.viewport(390, 844);
    const [, label, value] = partsOf(screen.getByRole("listitem"));
    expect(value!.left).toBeGreaterThanOrEqual(label!.right);
  } finally {
    await page.viewport(...size);
  }
});
