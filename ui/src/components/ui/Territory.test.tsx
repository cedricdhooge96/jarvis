import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, test, vi } from "vitest";
import { userEvent } from "vitest/browser";
import "../../index.css";
import { DESKTOP_HIVE, PHONE_HIVE } from "../../model/geometry";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW } from "../test-support";
import { Territory } from "./Territory";

afterEach(cleanup);

const COUNTS = [
  { key: "merged", text: "2 of 6 merged", tone: "merged" },
  { key: "asks", text: "1 asks you", tone: "question" },
  { key: "blocked", text: "1 blocked", tone: "blocked" },
  { key: "open", text: "1 task open", tone: null },
] as const;

const SLATE_DEEP = "rgb(36, 56, 74)";
const MUTED = "rgb(143, 166, 186)";
const GOLD = "rgb(242, 184, 75)";
const FG = "rgb(220, 234, 245)";

/** Whether anything under `root` runs an animation or a transition now. */
function moves(root: Element): boolean {
  return [root, ...root.querySelectorAll("*")].some((element) => {
    const style = getComputedStyle(element);
    return style.animationName !== "none" || element.getAnimations().length > 0;
  });
}

describe("Territory.Ground", () => {
  test("fills its tiles with the ground and draws one edge round them, under the cells, taking no pointer", async () => {
    await atWindow(DESKTOP_WINDOW, () => {
      render(
        <div className="hive-field" style={{ height: "400px" }} data-testid="field">
          <Territory.Ground ground={[{ x: 0, y: 0 }, { x: 0, y: 130 }]} phoneGround={[{ x: 0, y: 0 }]} />
        </div>,
      );
      const wide = screen.getByTestId("field").querySelector<SVGSVGElement>("svg[data-part=ground-wide]")!;
      expect(getComputedStyle(wide).pointerEvents).toBe("none");
      const tiles = wide.querySelectorAll("polygon[data-part=tile]");
      expect(tiles).toHaveLength(2);
      expect(getComputedStyle(tiles[0]!).fill).toBe(SLATE_DEEP);
      const edge = wide.querySelector("path[data-part=edge]")!;
      expect(getComputedStyle(edge).stroke).toBe(MUTED);
      // The shared side between the two tiles draws no line: ten sides of twelve.
      expect(edge.getAttribute("d")?.split("M")).toHaveLength(11);
      expect(getComputedStyle(screen.getByTestId("field").querySelector("svg[data-part=ground-narrow]")!).display).toBe("none");
      expect(moves(wide), "the ground never moves").toBe(false);
    });
  });

  test("a phone draws its own ground at the phone's slots", async () => {
    await atWindow(PHONE_WINDOW, () => {
      render(
        <div className="hive-field" data-testid="field">
          <Territory.Ground ground={[{ x: 0, y: 0 }]} phoneGround={[{ x: 84, y: 48 }]} />
        </div>,
      );
      const narrow = screen.getByTestId("field").querySelector("svg[data-part=ground-narrow]")!;
      expect(getComputedStyle(narrow).display).not.toBe("none");
      expect(narrow.querySelector("polygon")?.getAttribute("points")).toBe(`${84 + PHONE_HIVE.width / 4},48 ${84 + (3 * PHONE_HIVE.width) / 4},48 196,96.5 ${84 + (3 * PHONE_HIVE.width) / 4},145 ${84 + PHONE_HIVE.width / 4},145 84,96.5`);
      expect(DESKTOP_HIVE.width).toBe(150);
    });
  });
});

describe("Territory.Tab", () => {
  function tab(selected = false, onOpen = vi.fn()) {
    render(
      <div className="hive-field" style={{ height: "400px" }}>
        <Territory.Tab box={{ x: 121, y: 5, width: 251 }} name="E40" title="Checkout redesign" progress="2/6" aria-label="E40 · Checkout redesign · 2 of 6 merged" selected={selected} onOpen={onOpen} />
      </div>,
    );
    return { button: screen.getByLabelText("E40 · Checkout redesign · 2 of 6 merged"), onOpen };
  }

  test("is a button named by its words, placed at its box, in the ground's look; it never moves", async () => {
    await atWindow(DESKTOP_WINDOW, () => {
      const { button } = tab();
      const style = getComputedStyle(button);
      expect([style.left, style.top, style.width, style.height]).toEqual(["121px", "5px", "251px", "30px"]);
      expect(style.backgroundColor).toBe(SLATE_DEEP);
      expect(style.borderTopColor).toBe(MUTED);
      expect(style.color).toBe(FG);
      expect(style.textTransform).toBe("uppercase");
      expect(button).toHaveTextContent("E40·Checkout redesign·2/6");
      expect(screen.getByRole("button", { name: "E40 · Checkout redesign · 2 of 6 merged" })).toBe(button);
      expect(button).toHaveAttribute("aria-pressed", "false");
      expect(moves(button)).toBe(false);
    });
  });

  test("a click, Enter or Space opens the epic", async () => {
    await atWindow(DESKTOP_WINDOW, async () => {
      const { button, onOpen } = tab();
      await userEvent.click(button);
      button.focus();
      await userEvent.keyboard("{Enter}");
      await userEvent.keyboard(" ");
      expect(onOpen).toHaveBeenCalledTimes(3);
    });
  });

  test("selected, it wears the selection's line (issue #34)", async () => {
    await atWindow(DESKTOP_WINDOW, () => {
      const { button } = tab(true);
      expect(button).toHaveAttribute("aria-pressed", "true");
      expect(getComputedStyle(button).borderTopColor).not.toBe(MUTED);
    });
  });

  test("a phone shows no tab: its epic cell is the fold", async () => {
    await atWindow(PHONE_WINDOW, () => {
      const { button } = tab();
      expect(getComputedStyle(button).display).toBe("none");
    });
  });
});

describe("Territory.Counts", () => {
  test("each count is a word, a coloured one after its dot; the line names the epic first", async () => {
    await atWindow(DESKTOP_WINDOW, () => {
      render(<Territory.Counts name="E40" counts={COUNTS} label="E40 · Checkout redesign" onOpen={vi.fn()} />);
      const line = screen.getByTestId("territory-counts-E40");
      expect(line).toHaveTextContent("E40 · 2 of 6 merged · 1 asks you · 1 blocked · 1 task open");
      const asks = screen.getByText("1 asks you");
      expect(getComputedStyle(asks).color).toBe(GOLD);
      expect(asks.parentElement?.querySelector("[data-part=dot]")).not.toBeNull();
      expect(screen.getByText("1 task open").parentElement?.querySelector("[data-part=dot]")).toBeNull();
      expect(moves(line)).toBe(false);
    });
  });

  test("the line is a button that opens the epic, a phone's way to it (the tab is a desktop's): 44px tall there", async () => {
    const onOpen = vi.fn();
    await atWindow(PHONE_WINDOW, async () => {
      render(<Territory.Counts name="E40" counts={COUNTS} label="E40 · Checkout redesign" onOpen={onOpen} />);
      const button = screen.getByRole("button", { name: "Open E40 · Checkout redesign" });
      expect(button.getBoundingClientRect().height).toBeGreaterThanOrEqual(44);
      await userEvent.click(button);
      expect(onOpen).toHaveBeenCalledOnce();
    });
  });
});
