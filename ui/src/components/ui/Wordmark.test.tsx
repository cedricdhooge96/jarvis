import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { Wordmark } from "./Wordmark";

afterEach(unmountAll);

test("Wordmark reads JARVIS in the display face", () => {
  render(<Wordmark />);
  const mark = screen.getByText("JARVIS");
  expect(getComputedStyle(mark).fontFamily).toContain("Orbitron");
  expect(getComputedStyle(mark).fontWeight).toBe("700");
});
