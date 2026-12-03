/**
 * The HUD's roles (Remote Part B, spec §5.2 "Roles"): the desktop app, which has a shell, and a
 * remote tab of the engine's gateway, which has none (the role fact is `shell === null`, Ruling
 * RB-11). A remote client may do everything but change what could break the host: the engine
 * refuses those requests (`Request::remote_allowed`), and the HUD restates the rule here so it
 * can disable their controls first. Pure: no DOM.
 */
import type { EngineState } from "../protocol/generated/EngineState";
import type { GatewayView } from "../protocol/generated/GatewayView";
import type { RepoSettings } from "../protocol/generated/RepoSettings";
import type { Request } from "../protocol/generated/Request";
import { clockTime } from "./time";

export type Role = "desktop" | "remote";

/** The role of a HUD that has a shell or not. */
export function roleOf(hasShell: boolean): Role {
  return hasShell ? "desktop" : "remote";
}

/**
 * The requests the engine refuses from a remote client: the hosts, the gateway, the Remote HUD's switch (user-flow
 * P6, D4) and the dev seam. A paired device may answer a PAIR card (`gateway.answer`).
 */
const DESKTOP_ONLY_REQUESTS: ReadonlySet<Request["type"]> = new Set<Request["type"]>([
  "hosts.set",
  "host.test",
  "gateway.set",
  "gateway.pair",
  "gateway.revoke",
  "gateway.keep",
  "remote.on",
  "remote.off",
  "remote.check",
  "dev.apply",
]);

/**
 * The repository settings a remote tab may lower and never raise (spec §5, §8.5, call 30): the
 * engine refuses a remote doc above the current value, so the HUD offers only values at or below it.
 */
export const LOWER_ONLY_REPO_SETTINGS = ["workerFloor", "workerCeiling"] as const satisfies readonly (keyof RepoSettings)[];

/** A setting's mark where the role may not change it (a desktop-only value on a remote tab). */
export const READ_ONLY_REPO_NOTE = "read only · set at the desktop";

/** What the engine says to a remote doc that raises one of them (Task 10's refusal), shown before Apply. */
export const REMOTE_RAISE_REFUSAL = "a remote tab may lower the floor, the ceiling and the rater's model, not raise them";

/**
 * Why a remote tab cannot put a repository setting back to its default (whole-branch review I6):
 * the engine keeps the desktop's value of every key a remote doc leaves out (U2).
 */
export const REMOTE_DEFAULT_LINE = "set back to its default at the desktop";

/**
 * Whether `role` may change what runs (issue #10): the Setup's command rows, permissions and machines, a repository
 * flow's instructions, full prompts, step 9 and own steps, My defaults (its flows, mode, allow list and highest model)
 * and ALWAYS ALLOW on a permission card. The desktop always; a remote tab only while the desktop's switch
 * "Paired devices can change commands and instructions" is on (`gateway.devicesChangeWhatRuns`), which the engine reads at
 * each doc (`remote_edit::judge`), so the HUD restates it to offer the controls first.
 */
export function mayChangeWhatRuns(role: Role, gateway: Pick<GatewayView, "devicesChangeWhatRuns"> | null): boolean {
  return role === "desktop" || gateway?.devicesChangeWhatRuns === true;
}

/** Whether `role` may send a request of `type`. */
export function maySend(role: Role, type: Request["type"]): boolean {
  return role === "desktop" || !DESKTOP_ONLY_REQUESTS.has(type);
}

/**
 * Whether `role` may answer Question `question` with `answer`: a remote client may not Remove a clean-up card's
 * worktree (spec §10 rule 7), as the engine refuses it (`clean_up::refuses_remotely`: the id's `clean-up-` lead,
 * the answer trimmed, in any case).
 */
export function mayAnswer(role: Role, question: string, answer: string): boolean {
  return role === "desktop" || !(question.startsWith("clean-up-") && answer.trim().toLowerCase() === "remove");
}

/** Why a remote client's Remove is not sent: the engine's `REMOVE_AT_THE_DESKTOP`, as a sentence. */
export const REMOVE_AT_THE_DESKTOP = "Removing work that is not pushed is done at the desktop.";

/** The Settings sections whose changes the engine refuses from a remote client, and those changes. */
const SECTION_CHANGES = {
  hosts: ["hosts.set", "host.test"],
  gateway: ["gateway.set", "gateway.pair", "gateway.revoke", "gateway.keep", "remote.on", "remote.off", "remote.check"],
} as const satisfies Record<string, readonly Request["type"][]>;

export type GuardedSection = keyof typeof SECTION_CHANGES;

/**
 * Whether `role` only reads `section`: its values shown as text, its fields, forms and the buttons
 * that change it left out (a phone can neither hover a disabled control's tooltip nor read a cut
 * field), what the engine allows from anywhere kept (a host's Rescan).
 */
export function isReadOnly(role: Role, section: GuardedSection): boolean {
  return SECTION_CHANGES[section].some((type) => !maySend(role, type));
}

/** A read-only section's tag, in its head, over its line. */
export const READ_ONLY_TAG = "Read only · changed at the desktop";

/** Why each section a remote client only reads is read only, and what still works from here. */
const READ_ONLY_LINES: Record<GuardedSection, string> = {
  hosts: "Read only on this device. A wrong host setting can cut the desktop off, so hosts are changed there. Rescan works from here.",
  gateway: "Read only on this device. Turning it off, pairing and revoking are done at the desktop, so a lost device cannot pair another.",
};

/** A read-only section's line, under its tag. */
export function readOnlyLine(section: GuardedSection): string {
  return READ_ONLY_LINES[section];
}

/** A section's read-only note for `role`: its tag and its line, or none where `role` may change it. */
export function readOnlyNote(role: Role, section: GuardedSection): { tag: string; line: string } | null {
  return isReadOnly(role, section) ? { tag: READ_ONLY_TAG, line: readOnlyLine(section) } : null;
}

/**
 * What a phone may do here, as board 7.6 says it under the folded hive (§10 rule 7): a remote tab on a phone's screen
 * shows it; the desktop's own window does not.
 */
export const PHONE_MAY_LINE =
  "This phone may answer cards, allow or deny, message and pause. Machines, permission lists and model limits stay on the desktop.";

/** Issue #10: the same while the desktop lets paired devices change what runs. */
export const PHONE_MAY_CHANGE_LINE =
  "This phone may answer cards, allow, always allow or deny, message and pause, and change commands, instructions and My defaults. Machines, usage limits and pairing stay on the desktop.";

/** What a phone may do, as the desktop's switch for what runs says (issue #10). */
export function phoneMayLine(gateway: Pick<GatewayView, "devicesChangeWhatRuns"> | null): string {
  return mayChangeWhatRuns("remote", gateway) ? PHONE_MAY_CHANGE_LINE : PHONE_MAY_LINE;
}

/** The engine banner's headline in each state but `ready`. */
const DESKTOP_HEADLINES: Record<Exclude<EngineState, "ready">, string> = {
  starting: "Starting the engine…",
  restarting: "The engine stopped; restarting…",
  stopped: "Engine stopped",
  "out-of-date": "Engine out of date",
};

/**
 * A remote tab's: its socket's states are its connection to the desktop (`WebTransport`), and its
 * out of date is its own page's (the engine closed it for another protocol, `4400`).
 */
const REMOTE_HEADLINES: Record<Exclude<EngineState, "ready">, string> = {
  starting: "Connecting to the desktop…",
  // Board 7.6's FAILS line: the desktop is off or asleep, or its link went; the tab tries again by itself.
  restarting: "Jarvis is not reached.",
  stopped: "Engine stopped",
  "out-of-date": "Page out of date",
};

/** What a script driving the page reads on its root (`data-hud-state`): `out-of-date` while the page is older than its engine, else nothing. */
export function hudStateOf(state: EngineState): "out-of-date" | undefined {
  return state === "out-of-date" ? "out-of-date" : undefined;
}

/** When a remote tab's last data came (board 7.6: "Last data 10:00."): its latest snapshot's time; none before any came. */
export function lastDataLine(at: number | null): string | null {
  return at === null ? null : `Last data ${clockTime(new Date(at).toISOString())}.`;
}

/** What the engine banner says in `state`, in `role`'s words. */
export function engineHeadline(state: Exclude<EngineState, "ready">, role: Role): string {
  return (role === "desktop" ? DESKTOP_HEADLINES : REMOTE_HEADLINES)[state];
}
