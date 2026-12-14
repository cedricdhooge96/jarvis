import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import type { Tone } from "../../model/types";
import { OwnerChip } from "./OwnerChip";

afterEach(unmountAll);

const CYAN = ["rgb(13, 42, 58)", "rgb(79, 216, 255)"];
const RED = ["rgb(26, 13, 18)", "rgb(255, 90, 102)"];
const GOLD = ["rgb(23, 19, 10)", "rgb(242, 184, 75)"];
const GREEN = ["rgb(12, 28, 42)", "rgb(91, 227, 154)"];
const MERGE = ["rgb(12, 31, 22)", "rgb(91, 227, 154)"];
const GREEN_SOFT = ["rgb(12, 28, 42)", "rgb(127, 211, 165)"];
const MUTED = ["rgb(12, 28, 42)", "rgb(143, 166, 186)"];
const VIOLET = ["rgb(26, 19, 48)", "rgb(195, 155, 255)"];
const ORANGE = ["rgb(31, 16, 8)", "rgb(255, 140, 66)"];

/** Each tone's tint and word. */
const LOOKS: Record<Tone, string[]> = {
  start: GOLD,
  plan: VIOLET,
  // Ruling R20: the REPORT cell's word is "needs you" gold.
  report: GOLD,
  design: VIOLET,
  merge: MERGE,
  question: GOLD,
  review: GOLD,
  qa: ORANGE,
  permission: GOLD,
  blocked: RED,
  merged: GREEN_SOFT,
  working: CYAN,
  idle: MUTED,
  success: GREEN,
  danger: RED,
  progress: CYAN,
  attention: GOLD,
  inactive: MUTED,
};

test("OwnerChip renders each tone on its tint, in a hexagon 26px tall", () => {
  const tones = Object.keys(LOOKS) as Tone[];
  render(
    <>
      {tones.map((tone) => (
        <OwnerChip key={tone} tone={tone}>
          {tone}
        </OwnerChip>
      ))}
    </>,
  );
  const look = (text: string) => {
    const style = getComputedStyle(screen.getByText(text));
    return [style.backgroundColor, style.color];
  };
  expect(Object.fromEntries(tones.map((tone) => [tone, look(tone)]))).toEqual(LOOKS);

  const chip = screen.getByText("progress");
  const style = getComputedStyle(chip);
  expect(chip.tagName).toBe("SPAN");
  expect(style.height).toBe("26px");
  expect(style.paddingInline).toBe("16px");
  expect(style.fontSize).toBe("12px");
  expect(style.fontFamily).toContain("Share Tech Mono");
  expect(style.clipPath).toBe(
    "polygon(10px 0px, calc(100% - 10px) 0px, 100% 50%, calc(100% - 10px) 100%, 10px 100%, 0px 50%)",
  );
});

// Item 15 of the improvements: the chip of an Item whose Worker is starting pulses slowly (opacity only); still is
// the default, and with reduced motion the pulse is off.
// Board 0.1: a starting state fades over 3 s, the cell's ring and the panel's chip alike.
test("OwnerChip fades slowly while a Worker starts, and stands still otherwise", () => {
  render(
    <>
      <OwnerChip tone="working" motion="pulse">
        starting
      </OwnerChip>
      <OwnerChip tone="working">working</OwnerChip>
    </>,
  );
  const pulsing = getComputedStyle(screen.getByText("starting"));
  expect([pulsing.animationName, pulsing.animationDuration]).toEqual(["state-fade", "3s"]);
  expect(screen.getByText("starting").className).toContain("motion-reduce:animate-none");
  expect(getComputedStyle(screen.getByText("working")).animationName).toBe("none");
});
