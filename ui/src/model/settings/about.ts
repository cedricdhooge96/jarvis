/**
 * About's facts and rules (spec §6, About): GitHub's state, the agent's two usage windows and when a
 * Restart is over. Pure: no React, no transport; time is a parameter.
 */
import type { EngineState } from "../../protocol/generated/EngineState";
import type { GithubState } from "../../protocol/generated/GithubState";
import { usageReadout, type UsageSnapshot } from "../hud";
import { githubTone } from "../machines";
import { clockTime } from "../time";
import type { Tone } from "../types";

/** GitHub's fact: its words, and its tone (`githubTone`, the banner's), muted before anything was read. */
export type GithubFact = { text: string; tone: Extract<Tone, "success" | "attention" | "danger" | "inactive"> };

/** What a fact reads before the first snapshot. */
export const NOT_READ_YET = "not read yet";

/**
 * "ok"; "limited: graphql until 10:05"; "unreachable: <why>"; or, with no snapshot yet
 * (`SettingsView.github` null), "not read yet".
 */
export function githubFact(github: GithubState | null): GithubFact {
  if (github === null) {
    return { text: NOT_READ_YET, tone: "inactive" };
  }
  const tone = githubTone(github.state);
  switch (github.state) {
    case "ok":
      return { text: "ok", tone };
    case "limited":
      return { text: `limited: ${github.resource} until ${clockTime(github.until)}`, tone };
    case "unreachable":
      return { text: `unreachable: ${github.reason}`, tone };
  }
}

/** A window's key in About's words. */
const WINDOW_WORDS = { "5h": "5 h", "7d": "7 d" } as const;

/**
 * The account's usage windows as the reactor reads them (`usageReadout`: clamped, and empty once its
 * reset passed), in one line: "5 h: 42 % · 7 d: 17 %". Null when the workspace has none.
 */
export function agentWindowsText(usage: UsageSnapshot | null | undefined, now: number): string | null {
  const windows = usageReadout(usage, now)?.windows ?? [];
  if (windows.length === 0) {
    return null;
  }
  return windows.map(({ key, used }) => `${WINDOW_WORDS[key]}: ${used} %`).join(" · ");
}

/** How long a Restart waits for a new engine to be ready before it lets go and says so. */
export const RESTART_WAIT_MS = 30_000;

/** A Restart's press: the engine generation it was pressed on, and when (ms). */
export type RestartPress = { generation: number; at: number };

/** The engine now: the store's generation, the shell's status and the time (ms). */
export type EngineNow = { generation: number; state: EngineState; now: number };

/**
 * Whether a Restart is over: `ready` once a newer engine than the one it pressed on is ready,
 * `stopped` once a newer one stopped or is out of date (the banner then says why), `timeout`
 * `RESTART_WAIT_MS` after the press; null while it waits. The old engine's own states (it stops as
 * it is replaced) end nothing.
 */
export function restartEnd(pressed: RestartPress, engine: EngineNow): "ready" | "stopped" | "timeout" | null {
  if (engine.generation > pressed.generation) {
    if (engine.state === "ready") {
      return "ready";
    }
    if (engine.state === "stopped" || engine.state === "out-of-date") {
      return "stopped";
    }
  }
  return engine.now - pressed.at >= RESTART_WAIT_MS ? "timeout" : null;
}
