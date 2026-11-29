import { act, renderHook } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import { unmountAll } from "../components/test-support";
import { mayAdd } from "../model/machines";
import type { HostTestResult } from "../protocol/generated/HostTestResult";
import type { Reply } from "../protocol/generated/Reply";
import type { Request } from "../protocol/generated/Request";
import { useSshAdd } from "./useSshAdd";

afterEach(unmountAll);

const PASSED: HostTestResult = { steps: [{ step: "reach", ok: true, warn: false, detail: "ssh connected" }], passed: true };

/** The hook over a send whose `host.test`s wait, each answered by hand by its alias; `active` is Settings' open. */
function mountStep() {
  const sent: Request[] = [];
  const notices: (string | null)[] = [];
  const answers = new Map<string, (reply: Reply) => void>();
  const send = (request: Request) => {
    sent.push(request);
    if (request.type === "host.test") {
      const alias = request.kind.type === "ssh" ? request.kind.alias : "";
      return new Promise<Reply>((resolve) => answers.set(alias, resolve));
    }
    return Promise.resolve<Reply>({ req: request.req, ok: true, rev: 2 });
  };
  const hook = renderHook(({ active }) => useSshAdd({ send, onNotice: (text) => notices.push(text), active }), { initialProps: { active: true } });
  const answer = (alias: string, reply: Partial<Reply> = { ok: true, result: PASSED }) =>
    act(async () => answers.get(alias)?.({ req: alias, rev: 2, ok: true, ...reply } as Reply));
  return { hook, sent, notices, answer };
}

test("starts shut and empty; show opens the step, Cancel shuts it and drops the alias", () => {
  const { hook } = mountStep();
  expect([hook.result.current.open, hook.result.current.add.text]).toEqual([false, ""]);
  act(() => hook.result.current.show());
  act(() => hook.result.current.edit("acme-box"));
  expect([hook.result.current.open, hook.result.current.add.text]).toEqual([true, "acme-box"]);
  act(() => hook.result.current.cancel());
  expect([hook.result.current.open, hook.result.current.add.text]).toEqual([false, ""]);
});

test("Back shuts the step and keeps its alias and the test in flight, whose answer still counts", async () => {
  const { hook, answer } = mountStep();
  act(() => hook.result.current.show());
  act(() => hook.result.current.edit("acme-box"));
  act(() => void hook.result.current.test());
  act(() => hook.result.current.hide());
  expect([hook.result.current.open, hook.result.current.add.text]).toEqual([false, "acme-box"]);
  await answer("acme-box");
  act(() => hook.result.current.show());
  expect(mayAdd(hook.result.current.add)).toBe(true);
});

test("Test sends the trimmed alias as an ssh host; a passed answer opens Add, which closes the step once the engine takes it", async () => {
  const { hook, sent, answer } = mountStep();
  act(() => hook.result.current.show());
  act(() => hook.result.current.edit(" acme-box "));
  act(() => void hook.result.current.test());
  expect(sent).toMatchObject([{ type: "host.test", kind: { type: "ssh", alias: "acme-box" }, settings: { cloneRoots: [] } }]);
  await answer("acme-box");
  expect(mayAdd(hook.result.current.add)).toBe(true);

  const added: string[] = [];
  let went = false;
  await act(async () => {
    went = await hook.result.current.addHost((alias) => {
      added.push(alias);
      return Promise.resolve(true);
    });
  });
  expect([went, added, hook.result.current.open, hook.result.current.add.text]).toEqual([true, ["acme-box"], false, ""]);
});

test("an Add the engine refuses keeps the step open with its alias", async () => {
  const { hook, answer } = mountStep();
  act(() => hook.result.current.show());
  act(() => hook.result.current.edit("globex"));
  act(() => void hook.result.current.test());
  await answer("globex");
  await act(async () => void (await hook.result.current.addHost(() => Promise.resolve(false))));
  expect([hook.result.current.open, hook.result.current.add.text, hook.result.current.add.adding, mayAdd(hook.result.current.add)]).toEqual([true, "globex", false, true]);
});

test("Settings' close drops the step, its alias and a test in flight: a late answer then opens no Add", async () => {
  const { hook, sent, answer } = mountStep();
  act(() => hook.result.current.show());
  act(() => hook.result.current.edit("acme-box"));
  act(() => void hook.result.current.test());

  hook.rerender({ active: false });
  expect([hook.result.current.open, hook.result.current.add.text]).toEqual([false, ""]);

  hook.rerender({ active: true });
  act(() => hook.result.current.show());
  act(() => hook.result.current.edit("globex-box"));
  act(() => void hook.result.current.test());
  await answer("acme-box");
  expect([mayAdd(hook.result.current.add), hook.result.current.add.answer]).toEqual([false, null]);
  await answer("globex-box");
  expect(mayAdd(hook.result.current.add)).toBe(true);
  // Two runs, two ids: the second test's answer is the one that counts.
  expect(new Set(sent.map((request) => request.req)).size).toBe(2);
});

test("a refused test shows its reasons and says so in the HUD's notice", async () => {
  const { hook, notices, answer } = mountStep();
  act(() => hook.result.current.show());
  act(() => hook.result.current.edit("down"));
  act(() => void hook.result.current.test());
  await answer("down", { ok: false, error: { code: "invalid", message: "the alias may not start with -" } } as Partial<Reply>);
  expect(hook.result.current.add.answer?.reasons).toEqual(["the alias may not start with -"]);
  expect(notices).toEqual(["Test of down not sent: the alias may not start with -"]);
});
