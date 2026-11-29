/**
 * The first launch (user-flow P5, D1, D2; boards 3.1, 3.2, 1.1), pure: whether the two setup screens
 * show (while `workspace.setupPassed` is none, on the desktop only), which of the two shows, and what
 * the Machines screen says under its cards and whether its Continue is open. Whether Continue may go
 * on is the engine's `firstLaunch.mayContinue` (`machine_setup::may_continue`, Ruling P5-C6): the HUD reads it and
 * restates no machine rule. The cards are `machines.ts`'s. No DOM.
 */
import type { HostView } from "../protocol/generated/HostView";
import type { HudState } from "../protocol/generated/HudState";
import type { SnapshotFrame } from "../protocol/generated/SnapshotFrame";
import type { HostCandidate } from "../protocol/generated/HostCandidate";
import { continueList, proposedDistros, type Picks } from "./machines";
import type { Role } from "./role";

/** A remote tab of a store that is not set up yet shows this line and nothing else (D2). */
export const SET_UP_ON_DESKTOP = "Set up Jarvis on the desktop first.";


/** D17 (board 1.1): with no agent tool anywhere, the screen names the plan beside its link. */
export const NEEDS_A_PLAN = "Jarvis works with Claude Code. It needs a Claude plan.";
export const CLAUDE_PLAN_LINK = "https://claude.ai";

/** The two steps, in order (board 3.1's `1 Machines · 2 Repositories`). */
export const FIRST_LAUNCH_STEPS = [
  { id: "machines", label: "1 Machines" },
  { id: "repositories", label: "2 Repositories" },
] as const;

export type FirstLaunchStep = (typeof FIRST_LAUNCH_STEPS)[number]["id"];

/** What the HUD shows for the first launch: nothing of it, the setup screens, or a remote tab's one line. */
export type FirstLaunchView = "off" | "setup" | "remote";

/** The first launch shows while the snapshot's workspace has no `setupPassed`; before the first snapshot it does not. */
export function firstLaunchOf(state: Pick<HudState, "workspace"> | null | undefined, role: Role): FirstLaunchView {
  // A merge case's partial state may hold no workspace: no first launch.
  const workspace = state?.workspace as HudState["workspace"] | undefined;
  if (workspace === undefined || (workspace.setupPassed !== undefined && workspace.setupPassed !== null)) {
    return "off";
  }
  return role === "desktop" ? "setup" : "remote";
}

/**
 * Where the screens are: the step the user reached, and whether Continue was pressed on the
 * Machines screen. After the press the Repositories screen shows once a machine is ready (the probe
 * of an added candidate lands later), and stays.
 */
export type FirstLaunchState = { step: FirstLaunchStep; continued: boolean };

export const FIRST_LAUNCH_START: FirstLaunchState = {
  step: "machines",
  continued: false,
};

export function stepShown(state: FirstLaunchState, ready: boolean): FirstLaunchStep {
  return state.step === "repositories" || (state.continued && ready) ? "repositories" : "machines";
}

/**
 * Whether Continue may go on, and why not (spec §5.3): the engine's `machine_setup::may_continue` on the snapshot,
 * one ticked machine with an agent tool and the GitHub CLI, both signed in, and one GitHub account (D5).
 */
export type MayContinue = { ok: boolean; why: string[] };

/** Said when the engine gives no reason: board 3.3's line. */
const NEEDS_ONE_MACHINE = "One agent tool and one code host are needed.";

/** The engine's `firstLaunch.mayContinue` and `why`; a snapshot without them (a fixture's) keeps Continue off. */
export function mayContinueOf(snapshot: Pick<SnapshotFrame, "firstLaunch">): MayContinue {
  return { ok: snapshot.firstLaunch?.mayContinue ?? false, why: snapshot.firstLaunch?.why ?? [] };
}

/**
 * The machine the Tie All clones a repository on that no machine holds: the engine's `firstLaunch.clonesOn`
 * (`repo_setup::all_clones_on`, P5-R33), never restated here; null with none.
 */
export function clonesOnOf(snapshot: Pick<SnapshotFrame, "firstLaunch">): string | null {
  return snapshot.firstLaunch?.clonesOn ?? null;
}

/** Continue is open while the engine says it may go on, or with a proposed candidate, which Continue adds (P5-R2). */
export function continueOpen(may: MayContinue, hosts: readonly HostView[], candidates: readonly HostCandidate[], picks: Picks): boolean {
  return may.ok || proposedDistros(hosts, candidates, picks).length > 0;
}

/**
 * The line under the cards (boards 3.1, 3.2, 3.3): board 3.1's when Jarvis proposed a candidate; board 3.2's "Jarvis
 * found everything. Nothing was changed." when Continue may go on and sends nothing, and only while nothing went out
 * from this screen (`sent`: a test, which uploads the helper, or a machine list); else the engine's reasons.
 */
export function machinesFoot(may: MayContinue, hosts: readonly HostView[], candidates: readonly HostCandidate[], picks: Picks, sent: boolean): string {
  if (proposedDistros(hosts, candidates, picks).length > 0) {
    return "Jarvis ticked the machines where it found an agent tool. One machine is enough.";
  }
  if (may.ok) {
    return continueList(hosts, candidates, picks) === null && !sent ? "Jarvis found everything. Nothing was changed." : "One machine is enough.";
  }
  return may.why.length > 0 ? may.why.join(" ") : NEEDS_ONE_MACHINE;
}
