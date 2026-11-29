import { formatDue } from "./date";

test("formats a due date", () => {
  expect(formatDue("2026-03-14")).toContain("2026");
});
