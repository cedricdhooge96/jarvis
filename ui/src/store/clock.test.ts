import { afterEach, describe, expect, test, vi } from "vitest";
import { systemClock } from "./clock";

afterEach(() => {
  vi.useRealTimers();
});

describe("clock", () => {
  test("the system clock ticks at 1 Hz while subscribed and holds its value between ticks", () => {
    vi.useFakeTimers({ now: Date.parse("2026-10-30T10:00:00.000Z") });
    const clock = systemClock();
    const listener = vi.fn();
    const unsubscribe = clock.subscribe(listener);
    const start = clock.now();
    vi.advanceTimersByTime(400);
    expect(clock.now()).toBe(start);
    vi.advanceTimersByTime(600);
    expect(listener).toHaveBeenCalledTimes(1);
    expect(clock.now()).toBe(start + 1_000);
    vi.advanceTimersByTime(2_000);
    expect(listener).toHaveBeenCalledTimes(3);
    unsubscribe();
    vi.advanceTimersByTime(5_000);
    expect(listener).toHaveBeenCalledTimes(3);
    expect(vi.getTimerCount()).toBe(0);
  });

  test("the system clock holds its value before anyone listens, and a first subscribe reads the time again", () => {
    vi.useFakeTimers({ now: Date.parse("2026-10-30T10:00:00.000Z") });
    const clock = systemClock();
    const start = clock.now();
    vi.advanceTimersByTime(250);
    // Two reads with no tick between them are equal, as React's snapshot check requires.
    expect(clock.now()).toBe(start);
    const unsubscribe = clock.subscribe(() => {});
    expect(clock.now()).toBe(start + 250);
    unsubscribe();
  });
});
