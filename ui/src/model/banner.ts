/**
 * The HUD's one banner slot: at most one banner shows,
 * the first of the failure, the notice, the stale line and the view-only line. Pure: no DOM.
 *
 * The app's engine status takes the failure's place; a notice waits behind it and shows once the engine is ready again. The app has no
 * stale line (offline comes from the engine status) and no view-only line (its one user owns the
 * data, §3 What the app removes). The GitHub and host notice (`liveNotice`, 1b §5) takes the
 * notice's place below a failure (Ruling 14d), after the HUD's own notice of a write it made. The
 * workspace's own facts stay until they clear, so each waits its turn and comes back: a batch's board
 * error (3B-U4) under the HUD's own notice and over a live notice, the pause (D6, board 6.6) last: it is
 * the user's own act, and the header says PAUSED with its Resume while a failure takes the slot.
 */
import type { EngineState } from "../protocol/generated/EngineState";
import type { LiveNotice } from "./machines";

/**
 * Which banner the slot shows: the engine status, the notice, a remote tab's new Questions
 * (`QuestionAlert`), the board error, the GitHub or host notice, the pause, or none; on the desktop, a paired device's
 * change of what runs (issue #10, `RemoteChangeBanner`) right after the HUD's own notice.
 */
export type ShownBanner = "engine" | "notice" | "remoteChange" | "alert" | "board" | "live" | "paused" | null;

/** What the workspace has to say in the slot: a batch's board error, and whether it is paused. */
export type WorkspaceFacts = { boardError: string | null; paused: boolean };

const NO_FACTS: WorkspaceFacts = { boardError: null, paused: false };

/**
 * `newQuestions` is a remote tab's count of Questions since its viewer last dismissed them: it
 * shows after the HUD's own notice and over the facts that stand until they clear, since it asks
 * the viewer to act and goes once dismissed. `remoteChanges` is the desktop's count of open notices of a paired device's
 * change of what runs (issue #10): it shows before the Questions, as it may ask to end that device's access.
 */
export function shownBanner(
  engine: EngineState,
  notice: string | null,
  live: LiveNotice | null = null,
  workspace: WorkspaceFacts = NO_FACTS,
  newQuestions = 0,
  remoteChanges = 0,
): ShownBanner {
  if (engine !== "ready") {
    return "engine";
  }
  if (notice !== null) {
    return "notice";
  }
  if (remoteChanges > 0) {
    return "remoteChange";
  }
  if (newQuestions > 0) {
    return "alert";
  }
  if (workspace.boardError) {
    return "board";
  }
  if (live !== null) {
    return "live";
  }
  return workspace.paused ? "paused" : null;
}

/** What the paused banner says after "Paused" (D6): no new starts, and how many agents still finish their step. */
export function pausedText(agents: number): string {
  if (agents === 0) {
    return "No new starts. No agent is at work.";
  }
  return agents === 1 ? "No new starts. 1 agent finishes its step." : `No new starts. ${agents} agents finish their step.`;
}

/** What the alert says of `count` new Questions. */
export function questionAlertText(count: number): string {
  return count === 1 ? "A new Question waits for you." : `${count} new Questions wait for you.`;
}

/** Why the board does not read, as the banner says it. */
export function boardErrorText(reason: string): string {
  return `The board could not be read: ${reason}. Jarvis reads it again at each poll.`;
}
