import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import type { Tone } from "../../model/types";
import { Ink } from "./Ink";

afterEach(unmountAll);

const GREEN = "rgb(91, 227, 154)";
const GREEN_SOFT = "rgb(127, 211, 165)";
const RED = "rgb(255, 90, 102)";
const CYAN = "rgb(79, 216, 255)";
const GOLD = "rgb(242, 184, 75)";
const MUTED = "rgb(143, 166, 186)";
const SLATE = "rgb(58, 82, 102)";
const VIOLET = "rgb(195, 155, 255)";
const ORANGE = "rgb(255, 140, 66)";

/** Each tone's colour. */
const COLOURS: Record<Tone, string> = {
  start: GOLD,
  plan: VIOLET,
  // Ruling R20: the REPORT cell's word is "needs you" gold.
  report: GOLD,
  design: VIOLET,
  merge: GREEN,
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
  inactive: SLATE,
};

test("Ink colours its words in each tone and nothing else", () => {
  const tones = Object.keys(COLOURS) as Tone[];
  render(
    <p>
      {tones.map((tone) => (
        <Ink key={tone} tone={tone}>
          {tone}
        </Ink>
      ))}
    </p>,
  );
  const colour = (text: string) => getComputedStyle(screen.getByText(text)).color;
  expect(Object.fromEntries(tones.map((tone) => [tone, colour(tone)]))).toEqual(COLOURS);
  const word = screen.getByText("danger");
  expect(word.tagName).toBe("SPAN");
  expect(word.getAttribute("class")).toBe("text-danger");
});

test("Ink's mono face sets a path in the mono font, in its tone (P5-R36)", () => {
  render(
    <p>
      into <Ink tone="progress" face="mono">~/Repositories</Ink>
    </p>,
  );
  const path = screen.getByText("~/Repositories");
  expect(getComputedStyle(path).fontFamily).toMatch(/^"Share Tech Mono"/);
});
