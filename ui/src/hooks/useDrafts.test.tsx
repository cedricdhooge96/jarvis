import { act, renderHook } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import { unmountAll } from "../components/test-support";
import { useDrafts } from "./useDrafts";

afterEach(unmountAll);

test("useDrafts keeps a draft per question id until it is cleared, and tells no draft from an emptied one", () => {
  const { result } = renderHook(() => useDrafts());
  expect(result.current.get("acme-demo-101-1")).toBeUndefined();

  act(() => result.current.set("acme-demo-101-1", "Next to the filter"));
  act(() => result.current.set("acme-demo-101-3", ""));
  expect(result.current.get("acme-demo-101-1")).toBe("Next to the filter");
  // An emptied draft is a draft: a text question's prefill does not come back.
  expect(result.current.get("acme-demo-101-3")).toBe("");

  act(() => result.current.clear("acme-demo-101-1"));
  expect(result.current.get("acme-demo-101-1")).toBeUndefined();
  expect(result.current.get("acme-demo-101-3")).toBe("");
});

test("useDrafts keeps set and clear the same across renders", () => {
  const { result } = renderHook(() => useDrafts());
  const { set, clear } = result.current;
  act(() => result.current.set("q", "a"));
  expect(result.current.set).toBe(set);
  expect(result.current.clear).toBe(clear);
});
