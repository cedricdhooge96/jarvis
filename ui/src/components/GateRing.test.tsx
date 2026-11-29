import { render } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../index.css";
import { GateRing } from "./GateRing";
import { unmountAll } from "./test-support";

afterEach(unmountAll);

test("GateRing mini draws one arc per gate in its colour, the running one dashed 3 2, hidden from assistive tech", () => {
  const view = render(<GateRing words={["conflict", "run", "ok", "na"]} kind="mini" />);
  const ring = view.container.querySelector("svg");
  expect(ring?.getAttribute("aria-hidden")).toBe("true");
  expect(ring?.getAttribute("viewBox")).toBe("0 0 30 30");
  expect(ring?.getAttribute("stroke-width")).toBe("3");
  const arcs = [...view.container.querySelectorAll("path")];
  expect(arcs.map((arc) => [arc.dataset["gate"], arc.dataset["word"]])).toEqual([
    ["1", "conflict"],
    ["2", "run"],
    ["3", "ok"],
    ["4", "na"],
  ]);
  expect(arcs.map((arc) => getComputedStyle(arc).strokeDasharray)).toEqual(["none", "3px, 2px", "none", "none"]);
  // The table's width in px at any size (fix round 1): the arcs do not scale their stroke with the ring.
  expect(arcs.map((arc) => arc.getAttribute("vector-effect"))).toEqual(["non-scaling-stroke", "non-scaling-stroke", "non-scaling-stroke", "non-scaling-stroke"]);
  // No draw-in (R19): no arc measures itself.
  expect(arcs.some((arc) => arc.hasAttribute("pathLength"))).toBe(false);
});

test("GateRing draws a gate again only when its word changes", () => {
  const view = render(<GateRing words={["ok", "run", "wait", "ok"]} kind="mini" />);
  const [first, second] = view.container.querySelectorAll("path");
  view.rerender(<GateRing words={["ok", "ok", "wait", "ok"]} kind="mini" />);
  const after = view.container.querySelectorAll("path");
  expect(after[0]).toBe(first);
  expect(after[1]).not.toBe(second);
});

// Board 0.1's arc colours: ok green; run cyan; wait and stale slate; na slate-deep; red, conflict, changes and differs red.
test("GateRing strokes each gate word in board 0.1's arc colour", () => {
  const view = render(
    <>
      <GateRing words={["ok", "red", "wait", "differs"]} kind="mini" />
      <GateRing words={["conflict", "run", "stale", "na"]} kind="mini" />
      <GateRing words={["na", "na", "changes", "run"]} kind="big" />
      <GateRing words={["ok", "wait", "na", "red"]} kind="small" />
    </>,
  );
  const strokes: Record<string, string> = {
    ok: "rgb(91, 227, 154)",
    run: "rgb(79, 216, 255)",
    wait: "rgb(58, 82, 102)",
    stale: "rgb(58, 82, 102)",
    na: "rgb(36, 56, 74)",
    red: "rgb(255, 90, 102)",
    conflict: "rgb(255, 90, 102)",
    changes: "rgb(255, 90, 102)",
    differs: "rgb(255, 90, 102)",
  };
  for (const arc of view.container.querySelectorAll("path")) {
    expect(getComputedStyle(arc).stroke, arc.dataset["word"]).toBe(strokes[arc.dataset["word"] ?? ""]);
  }
});

test("GateRing big has no halo and no track (R19), is named by its label, and crawls a running gate in 1.5 s", () => {
  const view = render(<GateRing words={["ok", "run", "wait", "na"]} kind="big" label="PR #120: no conflict" />);
  const ring = view.container.querySelector("svg");
  expect(ring?.getAttribute("role")).toBe("img");
  expect(ring?.getAttribute("aria-label")).toBe("PR #120: no conflict");
  expect(ring?.hasAttribute("aria-hidden")).toBe(false);
  expect(ring?.getAttribute("viewBox")).toBe("0 0 132 132");
  expect(ring?.getAttribute("stroke-width")).toBe("9");
  expect(ring?.querySelectorAll("circle")).toHaveLength(0);
  const arcs = [...view.container.querySelectorAll("path")];
  const run = getComputedStyle(arcs[1] as Element);
  expect([run.strokeDasharray, run.animationName, run.animationDuration]).toEqual(["3px, 2px", "state-crawl", "1.5s"]);
  expect(getComputedStyle(arcs[0] as Element).animationName).toBe("none");
});

test("GateRing mini is named by its label when it stands alone", () => {
  const view = render(<GateRing words={["ok", "ok", "wait", "ok"]} kind="mini" label="no conflict, checks green" />);
  const ring = view.container.querySelector("svg");
  expect(ring?.getAttribute("role")).toBe("img");
  expect(ring?.getAttribute("aria-label")).toBe("no conflict, checks green");
});
