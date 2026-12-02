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
const GOLD = "rgb(242, 184, 75)";

/** Whether anything under `root` runs an animation or a transition now. */
function moves(root: Element): boolean {
  return [root, ...root.querySelectorAll("*")].some((element) => {
    const style = getComputedStyle(element);
    return style.animationName !== "none" || element.getAnimations().length > 0;
  });
}

describe("Territory.Ground", () => {
  test("fills a hex per tile, 1.04 times its tile, so neighbours merge into one ground under the cells; no edge, no pointer (board P5-Flower)", async () => {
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
      expect(tiles[0]?.getAttribute("points")).toBe("36,-2.6 114,-2.6 153,65 114,132.6 36,132.6 -3,65");
      expect(wide.querySelector("path"), "no edge: the epic cell's ring is the territory's line").toBeNull();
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
      expect(narrow.querySelector("polygon")?.getAttribute("points")).toBe("110.88,46.06 169.12,46.06 198.24,96.5 169.12,146.94 110.88,146.94 81.76,96.5");
      expect(DESKTOP_HIVE.width).toBe(150);
      expect(PHONE_HIVE.width).toBe(112);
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

  test("the line is a button that opens the epic: 44px tall on a phone", async () => {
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
