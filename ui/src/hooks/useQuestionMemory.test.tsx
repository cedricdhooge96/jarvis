import { act, renderHook } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import { unmountAll } from "../components/test-support";
import { useQuestionMemory } from "./useQuestionMemory";

afterEach(unmountAll);

test("useQuestionMemory keeps QA marks, the open test and open rows per Question", () => {
  const { result } = renderHook(() => useQuestionMemory());
  expect(result.current.qaMarks("q-1").size).toBe(0);
  expect(result.current.qaOpenTest("q-1")).toBeNull();

  act(() => result.current.setQaMark("q-1", "QA1", { verdict: "pass", note: "" }));
  act(() => result.current.setQaMark("q-1", "QA2", { verdict: "fail", note: "All 240 runs." }));
  act(() => result.current.setQaOpenTest("q-1", "QA4"));
  act(() => result.current.toggleExpanded("q-2"));

  expect([...result.current.qaMarks("q-1")]).toEqual([
    ["QA1", { verdict: "pass", note: "" }],
    ["QA2", { verdict: "fail", note: "All 240 runs." }],
  ]);
  expect(result.current.qaMarks("q-9").size).toBe(0);
  expect(result.current.qaOpenTest("q-1")).toBe("QA4");
  expect([result.current.isExpanded("q-2"), result.current.isExpanded("q-1")]).toEqual([true, false]);

  act(() => result.current.setQaOpenTest("q-1", null));
  act(() => result.current.toggleExpanded("q-2"));
  expect([result.current.qaOpenTest("q-1"), result.current.isExpanded("q-2")]).toEqual([null, false]);
});

test("useQuestionMemory keeps a Plan card's picks per Question, none until the user picks", () => {
  const { result } = renderHook(() => useQuestionMemory());
  expect(result.current.planPicks("plan-1")).toBeNull();

  act(() => result.current.setPlanPicks("plan-1", [1, 0]));
  act(() => result.current.setPlanPicks("plan-1", [1, 2]));

  expect([result.current.planPicks("plan-1"), result.current.planPicks("plan-2")]).toEqual([[1, 2], null]);
});
