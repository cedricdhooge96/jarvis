import { useState } from "react";
import { engineHeadline, lastDataLine, roleOf } from "../model/role";
import type { EngineState } from "../protocol/generated/EngineState";
import type { EngineStatus as Status } from "../protocol/generated/EngineStatus";
import { refusalText, type ShellApi } from "../transport/shell";
import { Banner, type BannerProps } from "./ui/Banner";
import { Button } from "./ui/Button";
import { Pane } from "./ui/Pane";
import { ReloadButton, type ReloadButtonProps } from "./ui/ReloadButton";

/** A passing state is `progress`, a restart is `attention`, and one only the user can end is `danger`. */
const BANNER_TONES: Record<Exclude<EngineState, "ready">, BannerProps["tone"]> = {
  starting: "progress",
  restarting: "attention",
  stopped: "danger",
  "out-of-date": "danger",
};

export type EngineStatusProps = {
  engine: Status;
  /** The desktop's shell; null in a remote tab, which has no Restart (Ruling RB-11: the role is `shell === null`). */
  shell: ShellApi | null;
  /** When the HUD's latest snapshot came, in ms; null before the first. A remote tab that lost the desktop says it. */
  lastData?: number | null;
} & ReloadButtonProps;

/**
 * The shell's engine banner (spec §3, New): starting, restarting, stopped (with the last stderr
 * lines and Restart), out of date. Nothing while ready. A WSL distro is a host now (D1): its
 * state is the host's, not the engine's. A remote tab (no shell) words it as its connection to the
 * desktop (`engineHeadline`), has no Restart, and its out of date is the page's, with Reload; while it cannot reach
 * the desktop it says when its last data came (board 7.6: "Jarvis is not reached. Last data 10:00.").
 */
export function EngineStatus({ engine, shell, lastData = null, reload }: EngineStatusProps) {
  const [isRestarting, setRestarting] = useState(false);
  // A failed Restart speaks for the status it was pressed in: the next status frame (a new
  // `engine` object, even back to `stopped`) leaves it behind.
  const [failure, setFailure] = useState<{ during: Status; text: string } | null>(null);
  if (engine.state === "ready") {
    return null;
  }

  const role = roleOf(shell !== null);
  const pageOutOfDate = role === "remote" && engine.state === "out-of-date";
  const lastDataWords = role === "remote" && engine.state === "restarting" ? lastDataLine(lastData) : null;

  async function restart(desktop: ShellApi) {
    setRestarting(true);
    setFailure(null);
    try {
      await desktop.restartEngine();
    } catch (error) {
      setFailure({ during: engine, text: `Restart failed: ${refusalText(error)}` });
    } finally {
      setRestarting(false);
    }
  }

  return (
    <Banner as="div" tone={BANNER_TONES[engine.state]} place="hud" data-testid="engine-status" data-state={engine.state} {...(pageOutOfDate ? { role: "alert" } : {})}>
      <Banner.Row>
        <p className="font-mono text-sm/[inherit] tracking-wider uppercase">{engineHeadline(engine.state, role)}</p>
        {lastDataWords ? <p data-part="last-data">{lastDataWords}</p> : null}
        {engine.message ? <p className="min-w-0 flex-1 [overflow-wrap:break-word]">{engine.message}</p> : null}
        {engine.state === "stopped" && shell !== null ? (
          <Button data-action="engine-restart" disabled={isRestarting} onClick={() => void restart(shell)}>
            Restart
          </Button>
        ) : null}
        {pageOutOfDate ? <ReloadButton {...(reload ? { reload } : {})} /> : null}
      </Banner.Row>
      {engine.state === "stopped" && engine.stderrTail.length > 0 ? (
        <Pane as="pre" data-testid="engine-stderr">
          {engine.stderrTail.join("\n")}
        </Pane>
      ) : null}
      {failure?.during === engine ? (
        <p className="text-danger" role="alert">
          {failure.text}
        </p>
      ) : null}
    </Banner>
  );
}
