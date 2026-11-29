import { act, renderHook } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import { unmountAll } from "../components/test-support";
import { useSendLock } from "./useSendLock";

afterEach(unmountAll);

test("useSendLock holds an id from start to finish, and refuses a second start in the same tick", () => {
  const { result } = renderHook(() => useSendLock());
  expect(result.current.has("acme-demo-101")).toBe(false);

  let starts: boolean[] = [];
  act(() => {
    // Two presses before the locked render: only the first goes.
    starts = [result.current.start("acme-demo-101"), result.current.start("acme-demo-101"), result.current.start("acme-demo-102")];
  });
  expect(starts).toEqual([true, false, true]);
  expect(result.current.has("acme-demo-101")).toBe(true);

  act(() => result.current.finish("acme-demo-101"));
  expect([result.current.has("acme-demo-101"), result.current.has("acme-demo-102")]).toEqual([false, true]);
});
