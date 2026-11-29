import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { ReadOnlyValue } from "./ReadOnlyValue";

afterEach(unmountAll);

test("ReadOnlyValue shows its words in the mono face, named for a spec, and breaks a long one", () => {
  render(<ReadOnlyValue data-setup-row="install">pnpm install --frozen-lockfile</ReadOnlyValue>);

  const value = screen.getByText("pnpm install --frozen-lockfile");
  expect(value.dataset["part"]).toBe("read-only-value");
  expect(value.dataset["setupRow"]).toBe("install");
  expect(getComputedStyle(value).fontFamily).toMatch(/mono/i);
  expect(getComputedStyle(value).overflowWrap).toBe("break-word");
});
