import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { RESTART_WAIT_MS, restartEnd, type RestartPress } from "../model/settings/about";
import type { EngineState } from "../protocol/generated/EngineState";
import type { Clock } from "../store/clock";
import { refusalText, type ShellApi } from "../transport/shell";

export type EngineRestart = {
  /** A Restart is on its way: from the press until a newer engine is ready, it stopped, or `RESTART_WAIT_MS` passed. */
  restarting: boolean;
  /** Asks the shell to restart the engine; a press while one waits sends nothing. */
  restart(): void;
};

type EngineRestartOptions = {
  /** The desktop's shell; null in a remote tab, which has no Restart. */
  shell: ShellApi | null;
  /** The shell's engine status now. */
  engine: EngineState;
  /** The store's engine generation now. */
  generation: number;
  /** The HUD's clock: the wait gives up `RESTART_WAIT_MS` after the press. */
  clock: Clock;
  onNotice(text: string | null): void;
};

const NO_SUBSCRIPTION = () => () => {};

/**
 * About's Restart the engine, held by the HUD so it outlives a switch of Settings' section and the
 * dialog. The shell's `engine_restart` only queues the restart and answers at once, so the press
 * holds until the engine comes back (`restartEnd`): a newer generation ready, or stopped (the
 * engine banner says why), or, after `RESTART_WAIT_MS`, it lets go and says so in the notice. A
 * refused restart lets go at once, its reason in the notice.
 */
export function useEngineRestart({ shell, engine, generation, clock, onNotice }: EngineRestartOptions): EngineRestart {
  const [pressed, setPressed] = useState<RestartPress | null>(null);
  // A ref as well as state, so a second press in the same tick (before the locked render) sends nothing.
  const held = useRef(false);

  // The clock is read only while a press waits, and only as the model's word on it.
  const end = useSyncExternalStore(pressed === null ? NO_SUBSCRIPTION : clock.subscribe, () =>
    pressed === null ? null : restartEnd(pressed, { generation, state: engine, now: clock.now() }),
  );
  // An ended wait lets go at once (state adjusted while rendering, so no frame shows it locked).
  if (pressed !== null && end !== null) {
    setPressed(null);
    if (end === "timeout") {
      onNotice(`The engine did not come back within ${RESTART_WAIT_MS / 1000} s; Restart can be pressed again.`);
    }
  }

  // The ref lets go once the wait has (refs are written outside render).
  useEffect(() => {
    if (pressed === null) {
      held.current = false;
    }
  }, [pressed]);

  const restart = useCallback(() => {
    if (shell === null || held.current) {
      return;
    }
    held.current = true;
    setPressed({ generation, at: clock.now() });
    shell.restartEngine().catch((error: unknown) => {
      setPressed(null);
      onNotice(`The engine could not restart: ${refusalText(error)}`);
    });
  }, [shell, generation, clock, onNotice]);

  return { restarting: pressed !== null, restart };
}
