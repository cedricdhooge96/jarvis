import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../index.css";
import type { EngineState } from "../protocol/generated/EngineState";
import { EngineStatus } from "./EngineStatus";
import { atWindow, DESKTOP_WINDOW, fakeShell, PHONE_WINDOW, unmountAll } from "./test-support";

afterEach(unmountAll);

test("EngineStatus shows stopped with stderr tail and Restart", async () => {
  const fake = fakeShell();
  render(
    <EngineStatus
      engine={{ state: "stopped", message: "store.json is unreadable", stderrTail: ["line one", "line two"] }}
      shell={fake.shell}
    />,
  );
  const banner = screen.getByTestId("engine-status");
  expect(banner.dataset["state"]).toBe("stopped");
  expect(banner.textContent).toContain("store.json is unreadable");
  expect(screen.getByTestId("engine-stderr").textContent).toBe("line one\nline two");

  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Restart" })));
  expect(fake.calls.restart).toBe(1);
});

test("engine_status_has_no_starting_wsl_or_not_configured: EngineStatus names each state but ready, and hides when ready", () => {
  const { shell } = fakeShell();
  // Every state but `ready`, and no other: `satisfies` fails to compile when one is missing or
  // when a state D1 removed (WSL is a host kind now, not a mode of the shell) comes back.
  const texts = {
    starting: "Starting the engine",
    restarting: "The engine stopped; restarting",
    stopped: "Engine stopped",
    "out-of-date": "Engine out of date",
  } as const satisfies Record<Exclude<EngineState, "ready">, string>;
  for (const [state, text] of Object.entries(texts)) {
    const { unmount } = render(
      <EngineStatus engine={{ state: state as keyof typeof texts, message: null, stderrTail: [] }} shell={shell} />,
    );
    expect(screen.getByTestId("engine-status").textContent).toContain(text);
    expect(screen.queryByRole("button", { name: "Restart" }) === null).toBe(state !== "stopped");
    unmount();
  }
  render(<EngineStatus engine={{ state: "ready", message: null, stderrTail: [] }} shell={shell} />);
  expect(screen.queryByTestId("engine-status")).toBeNull();
});

test("a remote tab has no shell, so a stopped engine offers no Restart", () => {
  render(<EngineStatus engine={{ state: "stopped", message: null, stderrTail: [] }} shell={null} />);
  expect(screen.getByTestId("engine-status").textContent).toContain("Engine stopped");
  expect(screen.queryByRole("button", { name: "Restart" })).toBeNull();
});

test("a remote tab says it connects to the desktop, not that it starts the engine", () => {
  const { rerender } = render(<EngineStatus engine={{ state: "starting", message: null, stderrTail: [] }} shell={null} />);
  expect(screen.getByTestId("engine-status").textContent).toContain("Connecting to the desktop…");
  expect(screen.getByTestId("engine-status").textContent).not.toContain("engine");
  rerender(<EngineStatus engine={{ state: "restarting", message: "The connection to Jarvis was lost; reconnecting.", stderrTail: [] }} shell={null} />);
  // Board 7.6's FAILS line; with no data yet, no time.
  expect(screen.getByTestId("engine-status").textContent).toContain("Jarvis is not reached.");
  expect(screen.getByTestId("engine-status").textContent).not.toContain("The engine stopped");
  expect(screen.queryByText(/^Last data/)).toBeNull();
});

test("a remote tab that cannot reach the desktop says when its last data came; the desktop's banner does not", () => {
  const lastData = Date.parse("2026-10-30T10:00:00.000Z");
  const { rerender } = render(<EngineStatus engine={{ state: "restarting", message: null, stderrTail: [] }} shell={null} lastData={lastData} />);
  expect(screen.getByText(/^Last data \d\d:\d\d\.$/)).toBeTruthy();
  rerender(<EngineStatus engine={{ state: "restarting", message: null, stderrTail: [] }} shell={fakeShell().shell} lastData={lastData} />);
  expect(screen.queryByText(/^Last data/)).toBeNull();
});

test("a remote tab older than its engine says the page is out of date, and Reload reloads it", async () => {
  let reloads = 0;
  render(
    <EngineStatus
      engine={{ state: "out-of-date", message: "This page is older than Jarvis on the desktop: reload it.", stderrTail: [] }}
      shell={null}
      reload={() => (reloads += 1)}
    />,
  );
  const banner = screen.getByTestId("engine-status");
  expect(banner.textContent).toContain("Page out of date");
  expect(banner.textContent).toContain("reload it");
  // A script driving the page reads the overlay's words from an alert, not from the picture.
  expect(screen.getByRole("alert").textContent).toContain("reload it");

  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Reload" })));
  expect(reloads).toBe(1);
});

test("the desktop's out-of-date engine keeps its words and offers no Reload", () => {
  render(<EngineStatus engine={{ state: "out-of-date", message: null, stderrTail: [] }} shell={fakeShell().shell} />);
  expect(screen.getByTestId("engine-status").textContent).toContain("Engine out of date");
  expect(screen.queryByRole("button", { name: "Reload" })).toBeNull();
});

test("the stale Restart error clears when the engine reaches another state", async () => {
  const fake = fakeShell();
  fake.shell.restartEngine = () => Promise.reject("no window");
  const stopped = { state: "stopped", message: "store.json is unreadable", stderrTail: [] } as const;
  const view = render(<EngineStatus engine={{ ...stopped, stderrTail: [] }} shell={fake.shell} />);

  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Restart" })));
  expect(screen.getByRole("alert").textContent).toMatch(/^Restart failed: /);

  view.rerender(<EngineStatus engine={{ state: "restarting", message: null, stderrTail: [] }} shell={fake.shell} />);
  expect(screen.queryByRole("alert")).toBeNull();
  view.rerender(<EngineStatus engine={{ ...stopped, stderrTail: [] }} shell={fake.shell} />);
  expect(screen.queryByRole("alert")).toBeNull();
});

test("on the phone the banner stacks: its headline, its detail whole under it, then a full-width button", async () => {
  render(
    <div style={{ width: "358px" }}>
      <EngineStatus engine={{ state: "out-of-date", message: "connection lost", stderrTail: [] }} shell={null} reload={() => undefined} />
    </div>,
  );
  await atWindow(PHONE_WINDOW, () => {
    const banner = screen.getByTestId("engine-status");
    const headline = screen.getByText("Page out of date");
    const detail = screen.getByText("connection lost");
    const reload = screen.getByRole("button", { name: "Reload" });
    expect(detail.getBoundingClientRect().top).toBeGreaterThanOrEqual(headline.getBoundingClientRect().bottom);
    // One line: the words are not broken to fit beside the headline.
    expect(detail.getBoundingClientRect().height).toBeLessThan(2 * Number.parseFloat(getComputedStyle(detail).lineHeight));
    expect(getComputedStyle(detail).overflowWrap).not.toBe("anywhere");
    expect(reload.getBoundingClientRect().width).toBe(detail.parentElement!.getBoundingClientRect().width);
    expect(banner.getBoundingClientRect().width).toBe(358);
  });
  await atWindow(DESKTOP_WINDOW, () => {
    // Side by side on a desktop.
    const headline = screen.getByText("Page out of date");
    expect(screen.getByText("connection lost").getBoundingClientRect().top).toBeLessThan(headline.getBoundingClientRect().bottom);
  });
});
