import { render, screen } from "@testing-library/react";
import { useRef } from "react";
import { afterEach, expect, test } from "vitest";
import { unmountAll } from "../components/test-support";
import type { HistoryLine } from "../model/messages";
import { useHistoryScroll } from "./useHistoryScroll";

afterEach(unmountAll);

const lines = (count: number): HistoryLine[] =>
  Array.from({ length: count }, (_, index) => ({ time: `09:${String(index).padStart(2, "0")}`, line: `line ${index}` }));

function History({ shown, hidden = false }: { shown: HistoryLine[]; hidden?: boolean }) {
  const ref = useRef<HTMLOListElement>(null);
  useHistoryScroll(ref, shown);
  return (
    <ol ref={ref} aria-label="History" hidden={hidden} style={{ maxHeight: 60, overflowY: "auto", margin: 0 }}>
      {shown.map(({ time, line }) => (
        <li key={time}>
          {time} {line}
        </li>
      ))}
    </ol>
  );
}

const atEnd = (list: HTMLElement) => list.scrollTop + list.clientHeight >= list.scrollHeight - 1;

test("useHistoryScroll shows the newest line when the lines change, and only then", async () => {
  const { rerender } = render(<History shown={lines(8)} />);
  const list = screen.getByRole("list", { name: "History" });
  expect(list.scrollHeight).toBeGreaterThan(list.clientHeight);
  expect(atEnd(list)).toBe(true);

  // The viewer scrolls back; a render with the same lines leaves the list where it is.
  list.scrollTop = 0;
  rerender(<History shown={lines(8)} />);
  expect(list.scrollTop).toBe(0);

  rerender(<History shown={lines(9)} />);
  expect(atEnd(list)).toBe(true);
});

test("useHistoryScroll shows the newest line when the list opens", async () => {
  const { rerender } = render(<History shown={lines(8)} hidden />);
  rerender(<History shown={lines(8)} />);
  const list = screen.getByRole("list", { name: "History" });

  await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));

  expect(list.scrollTop).toBeGreaterThan(0);
  expect(atEnd(list)).toBe(true);
});

/** A history that has no list at first (a composer-only box), then gains one. */
function Growing({ shown, phase }: { shown: HistoryLine[]; phase: "none" | "folded" | "open" }) {
  const ref = useRef<HTMLOListElement>(null);
  useHistoryScroll(ref, phase === "none" ? [] : shown);
  return phase === "none" ? (
    <p>Message gh-101</p>
  ) : (
    <ol ref={ref} aria-label="History" hidden={phase === "folded"} style={{ maxHeight: 60, overflowY: "auto", margin: 0 }}>
      {shown.map(({ time, line }) => (
        <li key={time}>
          {time} {line}
        </li>
      ))}
    </ol>
  );
}

test("useHistoryScroll follows the list rendered now, not only the one at mount", async () => {
  const { rerender } = render(<Growing shown={lines(8)} phase="none" />);
  rerender(<Growing shown={lines(8)} phase="folded" />);
  rerender(<Growing shown={lines(8)} phase="open" />);
  const list = screen.getByRole("list", { name: "History" });

  await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));

  expect(list.scrollTop).toBeGreaterThan(0);
  expect(atEnd(list)).toBe(true);
});
