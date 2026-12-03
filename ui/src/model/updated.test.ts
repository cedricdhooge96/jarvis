import { describe, expect, test } from "vitest";
import { updatedText } from "./updated";

describe("the counts line's time of the last snapshot", () => {
  test("says updated at the minute, in the page's time zone", () => {
    expect(updatedText(Date.parse("2026-10-30T14:02:42.000Z"))).toMatch(/^updated \d\d:\d\d$/);
  });

  test("says nothing before any snapshot came", () => {
    expect(updatedText(null)).toBeNull();
  });
});
