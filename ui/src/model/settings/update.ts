/**
 * About's Updates fact (phase 4 plan, Task 5): what the shell's updater found, as one line, its tone
 * and the one action it offers. Pure: no React, no transport; time is a parameter.
 */
import { historyTime } from "../time";
import type { Tone } from "../types";

/**
 * What the shell's `update_check` found (`shell/src/update.rs`'s `UpdateStatus`, camelCase JSON tagged
 * by `state`). A shell command's answer, not a protocol frame: a remote tab has no shell and no updater.
 * Versions come without a leading `v`; `until` is RFC 3339. The release repository is public (D18): the shell
 * reads it with no token, so no state asks for one.
 */
export type UpdateStatus =
  | { state: "upToDate"; current: string }
  | { state: "available"; current: string; version: string; notes: string | null }
  | { state: "noBuild"; version: string }
  | { state: "unreachable"; reason: string }
  | { state: "rateLimited"; until: string };

/** The Updates fact's one action: install the release, or check again. */
export type UpdateAction = "install" | "retry";

/**
 * The shell's reason when GitHub answers 404 for the release (`shell/src/update.rs`): GitHub was reached, so the
 * line reads the reason alone, not "Cannot reach GitHub".
 */
export const NO_RELEASE = "GitHub found no release";

/** The Updates fact: its words, its tone and the action it offers, if any. */
export type UpdateLine = {
  text: string;
  tone: Extract<Tone, "success" | "danger" | "attention" | "inactive">;
  action: UpdateAction | null;
};

/**
 * The line for what the check found; `null` while it runs. A rate limit's time is the viewer's clock
 * ("14:05"), with the day first when it lifts on another day than `now` (`historyTime`).
 */
export function updateLine(status: UpdateStatus | null, now: Date): UpdateLine {
  if (status === null) {
    return { text: "Checking for updates…", tone: "inactive", action: null };
  }
  switch (status.state) {
    case "upToDate":
      return { text: `Up to date (v${status.current})`, tone: "success", action: null };
    case "available":
      return { text: `v${status.version} is ready`, tone: "attention", action: "install" };
    case "noBuild":
      return { text: `No build for this machine in v${status.version}`, tone: "inactive", action: null };
    case "unreachable":
      return { text: status.reason === NO_RELEASE ? NO_RELEASE : `Cannot reach GitHub: ${status.reason}`, tone: "danger", action: "retry" };
    case "rateLimited":
      return { text: `GitHub rate limit: try after ${historyTime(status.until, now.getTime())}`, tone: "attention", action: "retry" };
  }
}

/** The line when the shell refused the check itself: never a check that never ends. */
export function checkFailedLine(reason: string): UpdateLine {
  return { text: `Cannot check for updates: ${reason}`, tone: "danger", action: "retry" };
}

/** The line when an install failed before the app restarted: the app is as it was, and Retry checks again. */
export function installFailedLine(reason: string): UpdateLine {
  return { text: `Not installed: ${reason}`, tone: "danger", action: "retry" };
}

/** Where the About's check is: running, answered, or refused by the shell with its reason. */
export type UpdateRead = { state: "checking" } | { state: "read"; status: UpdateStatus } | { state: "failed"; reason: string };

/** The Updates fact now: an install's refusal first (it is the newest news), else the check's line. */
export function readLine(read: UpdateRead, installRefusal: string | null, now: Date): UpdateLine {
  if (installRefusal !== null) {
    return installFailedLine(installRefusal);
  }
  if (read.state === "failed") {
    return checkFailedLine(read.reason);
  }
  return updateLine(read.state === "read" ? read.status : null, now);
}

/** The version an Install would install: the available release's, else none (no Install offered). */
export function installable(read: UpdateRead): string | null {
  return read.state === "read" && read.status.state === "available" ? read.status.version : null;
}

/** What Install asks first while an agent lives (board 7.3): the restart stops the engine, not the agents. */
export function installQuestion(version: string): string {
  return `Agents are working. Install v${version} and restart?`;
}

/** The line under that question: the `--bg` agents outlive the engine, and the new one picks them up again. */
export const INSTALL_DETAIL = "The agents keep running.";
