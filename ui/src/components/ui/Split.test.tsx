import { render } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { resizeWindow, unmountAll, DESKTOP_WINDOW } from "../test-support";
import { Split } from "./Split";

const OPENED = [window.innerWidth, window.innerHeight] as const;

afterEach(async () => {
  unmountAll();
  await resizeWindow(OPENED);
});

test("two columns at the wide breakpoint: the rail look keeps its rail narrow", async () => {
  await resizeWindow(DESKTOP_WINDOW);
  render(
    <Split look="rail" data-part="split">
      <div>page</div>
      <div>rail</div>
    </Split>,
  );
  const split = document.querySelector<HTMLElement>("[data-part=split]")!;
  expect(getComputedStyle(split).display).toBe("grid");
  const [page, rail] = [...split.children] as HTMLElement[];
  expect(rail!.getBoundingClientRect().width).toBeLessThan(page!.getBoundingClientRect().width);
});
