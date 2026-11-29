import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { StateChip } from "./StateChip";

afterEach(unmountAll);

test("StateChip is the small square chip of a message's history line, on its tone's tint", () => {
  render(
    <>
      <StateChip tone="success">sent</StateChip>
      <StateChip tone="progress">resumed gh-101</StateChip>
      <StateChip tone="idle">sending</StateChip>
      <StateChip tone="danger">no agent</StateChip>
    </>,
  );
  const look = (text: string) => {
    const style = getComputedStyle(screen.getByText(text));
    return [style.backgroundColor, style.color];
  };
  expect(look("sent")).toEqual(["rgb(12, 28, 42)", "rgb(91, 227, 154)"]);
  expect(look("resumed gh-101")).toEqual(["rgb(13, 42, 58)", "rgb(79, 216, 255)"]);
  expect(look("sending")).toEqual(["rgb(12, 28, 42)", "rgb(143, 166, 186)"]);
  expect(look("no agent")).toEqual(["rgb(26, 13, 18)", "rgb(255, 90, 102)"]);
  // `.state-chip`: no hexagon, a 6px inset and 12px text.
  const style = getComputedStyle(screen.getByText("sent"));
  expect(style.display).toBe("inline-block");
  expect(style.paddingInline).toBe("6px");
  expect(style.fontSize).toBe("12px");
  expect(style.clipPath).toBe("none");
});
