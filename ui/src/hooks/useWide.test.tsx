import { renderHook } from "@testing-library/react";
import { page } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import { unmountAll } from "../components/test-support";
import { useWide } from "./useWide";

afterEach(unmountAll);

test("useWide is true at the wide breakpoint and false below it, and follows the window as it changes", async () => {
  const size = [window.innerWidth, window.innerHeight] as const;
  try {
    await page.viewport(1440, 900);
    const { result } = renderHook(() => useWide());
    expect(result.current).toBe(true);

    await page.viewport(390, 844);
    await expect.poll(() => result.current).toBe(false);

    // 1200px is the breakpoint itself (75rem): wide.
    await page.viewport(1200, 800);
    await expect.poll(() => result.current).toBe(true);
    await page.viewport(1199, 800);
    await expect.poll(() => result.current).toBe(false);
  } finally {
    await page.viewport(...size);
  }
});
