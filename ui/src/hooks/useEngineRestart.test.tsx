import { act, renderHook } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import { manualClock, unmountAll } from "../components/test-support";
import { RESTART_WAIT_MS } from "../model/settings/about";
import type { EngineState } from "../protocol/generated/EngineState";
import type { ShellApi } from "../transport/shell";
import { useEngineRestart } from "./useEngineRestart";

afterEach(unmountAll);

type Engine = { generation: number; state: EngineState };

/** The hook over a shell whose `engine_restart` answers at once (it only queues the restart, as the real one does), counting each. */
function mountRestart(refusal?: string) {
  const clock = manualClock("2026-11-10T09:00:00Z");
  const notices: (string | null)[] = [];
  const calls = { restart: 0 };
  const shell: ShellApi = {
    restartEngine: () => {
      calls.restart += 1;
      return refusal === undefined ? Promise.resolve() : Promise.reject(refusal);
    },
    quit: () => Promise.resolve(),
    about: () => Promise.resolve({ dataDir: "", logPath: "" }),
    onNotificationClick: () => () => {},
    notifications: () => Promise.resolve(true),
    setNotifications: () => Promise.resolve(),
    clipboardImage: () => Promise.resolve(null),
    updateCheck: () => Promise.resolve({ state: "upToDate", current: "0.2.0" }),
    updateInstall: () => Promise.resolve(),
    onWindowView: () => () => {},
    openSignIn: () => Promise.resolve(),
  };
  const hook = renderHook(({ engine }: { engine: Engine }) => useEngineRestart({ shell, engine: engine.state, generation: engine.generation, clock, onNotice: (text) => notices.push(text) }), {
    initialProps: { engine: { generation: 1, state: "ready" } },
  });
  const press = () => act(async () => hook.result.current.restart());
  const engineIs = (engine: Engine) => hook.rerender({ engine });
  return { hook, clock, notices, calls, press, engineIs };
}

test("a Restart holds from the press until a newer engine is ready, though the shell answered at once", async () => {
  const { hook, calls, press, engineIs } = mountRestart();

  await press();
  const pressed = hook.result.current.restarting;
  engineIs({ generation: 1, state: "restarting" });
  engineIs({ generation: 2, state: "starting" });
  const starting = hook.result.current.restarting;
  engineIs({ generation: 2, state: "ready" });

  expect([pressed, starting, calls.restart]).toEqual([true, true, 1]);
  expect(hook.result.current.restarting).toBe(false);
});

test("a second press while it waits sends nothing", async () => {
  const { calls, press } = mountRestart();

  await press();
  await press();

  expect(calls.restart).toBe(1);
});

test("with no new engine ready within 30 s it lets go and says so", async () => {
  const { hook, clock, notices, press } = mountRestart();

  await press();
  act(() => clock.advance(RESTART_WAIT_MS - 1));
  const before = hook.result.current.restarting;
  act(() => clock.advance(1));

  expect(before).toBe(true);
  expect(hook.result.current.restarting).toBe(false);
  expect(notices).toEqual(["The engine did not come back within 30 s; Restart can be pressed again."]);
});

test("a refused restart lets go at once and goes to the notice", async () => {
  const { hook, notices, press } = mountRestart("no engine binary");

  await press();

  expect(hook.result.current.restarting).toBe(false);
  expect(notices).toEqual(["The engine could not restart: no engine binary"]);
});

test("a new engine that stopped ends the wait: the banner says why", async () => {
  const { hook, notices, press, engineIs } = mountRestart();

  await press();
  engineIs({ generation: 2, state: "stopped" });

  expect(hook.result.current.restarting).toBe(false);
  expect(notices).toEqual([]);
});
