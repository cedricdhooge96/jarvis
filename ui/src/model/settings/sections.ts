/**
 * Settings' section registry (spec §4): the one list of sections the rail, the phone list and Search
 * read. Each row says what is true now (its state line), whether it needs the user, and one mark.
 * Pure: no React, no transport.
 */
import type { HostView } from "../../protocol/generated/HostView";
import { remoteStage } from "../gateway";
import { githubTone, hostDown, hostNeedsYou } from "../machines";
import { toolsNeedYou } from "../toolRows";
import { repoRowsOf } from "../repoSettings";
import { isReadOnly, type GuardedSection, type Role } from "../role";
import type { Draft } from "./draft";
import { descriptorOf } from "./settings";
import type { SettingsView } from "./view";
import { NOT_READ_YET } from "./about";
import { agentsOverMachines } from "./limits";
import { holdsEvery } from "./words";
import { changedHere, MY_DEFAULTS } from "./flows";

export type SectionId = "limits" | "repositories" | "myDefaults" | "hosts" | "remote" | "about" | "quit";

export type SectionRow = {
  id: SectionId;
  group: "WORKSPACE" | "RUNNING" | "ACCESS" | "APP";
  label: string;
  /** What is true now, in one line. */
  state: string;
  /** `danger` or `attention` when the section needs the user (About: GitHub's own tone, `githubTone`). */
  tone: "plain" | "good" | "attention" | "danger";
  /**
   * One mark: STAGED, else MACHINE DOWN (red: a machine is down, P5-R31), else NEEDS YOU (gold: the user acts), else
   * READ ONLY on a remote client.
   */
  mark: "staged" | "down" | "needs" | "readOnly" | null;
  /** How many of the draft's changes are this section's. */
  staged: number;
};

/** What a section's state line reads now; `down` when the need is a machine that is down (P5-R31). */
type SectionState = Pick<SectionRow, "state" | "tone"> & { down?: boolean };

/** A count and its noun, singular for one. */
function counted(count: number, one: string, many: string = `${one}s`): string {
  return `${count} ${count === 1 ? one : many}`;
}

/**
 * Board 5.16's rail line: agents at once over every machine, then the week's use as the last reading said it
 * ("3 agents at once · 7 d 38 %"; the section's meter says when it reset since), then how many Items are held.
 */
function limitsState({ hosts, usage, holds }: SettingsView): SectionState {
  const week = usage?.sevenDay?.usedPercentage ?? null;
  const parts = [`${counted(agentsOverMachines(hosts), "agent")} at once`, ...(week === null ? [] : [`7 d ${Math.round(week)} %`]), ...(holds.length === 0 ? [] : [`${counted(holds.length, "Item")} held`])];
  return { state: parts.join(" · "), tone: "plain" };
}

function repositoriesState({ batchRepos, inbox, repos }: SettingsView): SectionState {
  const rows = repoRowsOf(batchRepos, inbox, repos);
  if (rows.length === 0) {
    return { state: "no repository yet", tone: "plain" };
  }
  const setHere = rows.flatMap((row) => row.settings).filter((setting) => setting.source === "set here").length;
  const repositories = counted(rows.length, "repository", "repositories");
  const state = [repositories, ...(setHere === 0 ? [] : [`${setHere} set here`])].join(" · ");
  return { state, tone: "plain" };
}

/** My defaults' line (board 3.11's rail: "flows, permissions, models"), with how many values it sets. */
function myDefaultsState({ myDefaults }: SettingsView): SectionState {
  if (myDefaults === null) {
    return { state: "flows, permissions, models", tone: "plain" };
  }
  const own = [myDefaults.permissionMode, myDefaults.allowList, myDefaults.workerFloor, myDefaults.workerCeiling].filter((shown) => shown.source.kind === "myDefault").length;
  const flows = myDefaults.flows.reduce((count, flow) => count + changedHere(flow, MY_DEFAULTS), 0);
  const set = own + flows;
  return { state: set === 0 ? "flows, permissions, models" : `flows, permissions, models · ${set} set`, tone: "plain" };
}

/** A host that is not connected, in a word. */
const HOST_WORDS: Record<Exclude<HostView["state"]["type"], "ok">, string> = {
  connecting: "connecting",
  // Parity N1: the card's word.
  unreachable: "down",
  "out-of-date": "out of date",
};

/**
 * Machines' line (boards 3.9, 3.11: "WSL Ubuntu · build-box"): the machines agents may run on, in the user's order,
 * each that is not connected with its word ("build-box unreachable"); an unticked machine is left out.
 */
function hostsState({ hosts }: SettingsView): SectionState {
  const ticked = hosts.filter((host) => host.settings.agents);
  const names = ticked.map((host) => (host.state.type === "ok" ? host.name : `${host.name} ${HOST_WORDS[host.state.type]}`));
  const allConnected = hosts.length > 0 && hosts.every((host) => host.state.type === "ok");
  // Red while a machine is down (stuck); gold while a ticked machine's tool row or helper asks the user to act (board 3.9).
  // Parity N1: down is unreachable only (`hostDown`); an out-of-date helper is the user's to act on, gold.
  const down = hosts.some(hostDown);
  const tone = down ? "danger" : hosts.some((host) => hostNeedsYou(host) || toolsNeedYou(host)) ? "attention" : allConnected ? "good" : "plain";
  return { state: names.length === 0 ? "no machine ticked" : names.join(" · "), tone, down };
}

function remoteState({ gateway }: SettingsView): SectionState {
  if (gateway === null) {
    return { state: "not read yet", tone: "plain" };
  }
  // Board 7.4's rail line: "on · 1 paired device"; a serve that failed, or the listener's error, in red.
  const devices = gateway.devices.length === 0 ? "no paired device" : counted(gateway.devices.length, "paired device");
  const stage = remoteStage(gateway);
  if (stage.kind === "off") {
    return { state: `off · ${devices}`, tone: "plain" };
  }
  if (gateway.error !== null) {
    return { state: gateway.error, tone: "danger" };
  }
  if (stage.kind === "failed") {
    return { state: `Tailscale: ${stage.reason}`, tone: "danger" };
  }
  return stage.kind === "starting" || !gateway.listening ? { state: "on · starting", tone: "plain" } : { state: `on · ${devices}`, tone: "good" };
}

function aboutState({ engineVersion, github }: SettingsView): SectionState {
  const githubLine = `GitHub ${github === null ? NOT_READ_YET : github.state}`;
  return {
    state: engineVersion === null ? githubLine : `engine v${engineVersion} · ${githubLine}`,
    // One rule with About's fact and the banner: GitHub limited is gold, unreachable red; nothing read yet is plain.
    tone: github === null ? "plain" : github.state === "ok" ? "good" : githubTone(github.state),
  };
}

/** Quit's line: what is true of the way out now. Never a need: GitHub's state is About's. */
function quitState({ role }: SettingsView): SectionState {
  return { state: role === "remote" ? "signed in on this browser" : "running · closing does not quit", tone: "plain" };
}

type SectionEntry = {
  id: SectionId;
  group: SectionRow["group"];
  /** Its label on a desktop and on a remote client. */
  label: string;
  remoteLabel?: string;
  /** More words Search finds it by; on a remote client `remoteKeywords` when it has its own. */
  keywords: readonly string[];
  remoteKeywords?: readonly string[];
  /** The `role.ts` section whose changes a remote client may not send. */
  guarded?: GuardedSection;
  stateOf(view: SettingsView): SectionState;
};

/**
 * The sections, in the rail's order: the groups of boards 3.11 and 3.12 (Decision D2, option L2 A): Workspace
 * (Machines, Repositories), Running, Access, App. Hosts and Limits
 * keep their ids and their words as keywords: Machines is found by "hosts", Limits and usage by "limits".
 */
const SECTIONS: readonly SectionEntry[] = [
  { id: "hosts", group: "WORKSPACE", label: "Machines", keywords: ["hosts", "machine", "wsl", "distro", "ssh", "clones", "rescan", "qa address"], guarded: "hosts", stateOf: hostsState },
  { id: "repositories", group: "WORKSPACE", label: "Repositories", keywords: ["repository", "rules", "merge", "gate", "permissions", "flows"], stateOf: repositoriesState },
  // Board 3.11's rail: My defaults under Repositories, the layer for every repository (D23).
  { id: "myDefaults", group: "WORKSPACE", label: "My defaults", keywords: ["defaults", "flows", "permissions", "models", "all repositories"], stateOf: myDefaultsState },
  { id: "limits", group: "RUNNING", label: "Limits and usage", keywords: ["limits", "agents", "workers", "usage", "holds"], stateOf: limitsState },
  { id: "remote", group: "ACCESS", label: "Remote HUD", keywords: ["gateway", "phone", "pair", "devices", "tailscale", "qr code", "revoke"], guarded: "gateway", stateOf: remoteState },
  { id: "about", group: "APP", label: "About", keywords: ["version", "engine", "github", "protocol", "data folder", "log", "agent windows", "usage"], stateOf: aboutState },
  // A remote tab cannot quit the desktop: its way out, in Quit's place, signs this browser out (`WebTransport.forget`).
  { id: "quit", group: "APP", label: quitHead("desktop").title, remoteLabel: quitHead("remote").title, keywords: ["quit", "restart", "engine"], remoteKeywords: ["sign out", "forget", "token"], stateOf: quitState },
];

/** A section's label in `view`'s role. */
function labelOf(entry: SectionEntry, view: SettingsView): string {
  return view.role === "remote" && entry.remoteLabel !== undefined ? entry.remoteLabel : entry.label;
}

/** A section's keywords in `view`'s role. */
function keywordsOf(entry: SectionEntry, view: SettingsView): readonly string[] {
  return view.role === "remote" && entry.remoteKeywords !== undefined ? entry.remoteKeywords : entry.keywords;
}

/** The sections whose label or keywords, in `view`'s role, have a word that starts with each of `words` (`queryWords`), in the rail's order. */
export function sectionsMatching(view: SettingsView, words: readonly string[]): SectionId[] {
  return SECTIONS.filter((entry) => holdsEvery([labelOf(entry, view), ...keywordsOf(entry, view)], words)).map((entry) => entry.id);
}

/** The rail's rows: always seven, in the spec's order, in either role. */
export function sectionRows(view: SettingsView, draft: Draft): SectionRow[] {
  const staged = new Map<SectionId, number>();
  for (const key of draft.keys()) {
    const section = descriptorOf(key)?.section;
    if (section !== undefined) {
      staged.set(section, (staged.get(section) ?? 0) + 1);
    }
  }
  return SECTIONS.map((entry) => {
    const { state, tone, down = false } = entry.stateOf(view);
    const count = staged.get(entry.id) ?? 0;
    const readOnly = entry.guarded !== undefined && isReadOnly(view.role, entry.guarded);
    const mark = count > 0 ? "staged" : down ? "down" : tone === "danger" || tone === "attention" ? "needs" : readOnly ? "readOnly" : null;
    return { id: entry.id, group: entry.group, label: labelOf(entry, view), state, tone, mark, staged: count };
  });
}

/**
 * The section a user opens first: the first that holds a staged change (a draft a close nobody
 * confirmed kept, Ruling SP-11), else the first that needs them, else Limits.
 */
export function firstSection(rows: readonly SectionRow[]): SectionId {
  return (rows.find((row) => row.staged > 0) ?? rows.find((row) => row.tone === "danger" || row.tone === "attention"))?.id ?? "limits";
}

/** What each section is for: the line under its heading (Quit's is by role, `quitLead`). */
const LEADS: Record<Exclude<SectionId, "quit">, string> = {
  limits: "How many agents run at once on each machine, how much of the plan is used, and what holds work now. A change waits for Apply.",
  repositories: "What Jarvis may do by itself in each repository. A value marked SET HERE differs from the default.",
  myDefaults: "The layer under every repository: flows, permissions and models. A repository's own value wins over it.",
  hosts: "Where agents may run. The same cards as in setup. Tick a machine to let agents run there.",
  remote: "Opens this HUD on your phone and your other devices, through Tailscale. Jarvis listens on this computer's loopback only.",
  about: "What is running.",
};

/** The sections with a lead of their own, in the rail's order (Quit's is by role, `quitHead`). */
export const SECTION_IDS: readonly Exclude<SectionId, "quit">[] = ["limits", "repositories", "myDefaults", "hosts", "remote", "about"];

/**
 * Each section's help (issue #6), under its lead when its About is pressed: what it holds, when Jarvis reads it, and an
 * example, in at most three sentences.
 */
const HELP: Record<Exclude<SectionId, "quit">, string> = {
  limits:
    "How many agents run at once on each machine, how much of the agent tool's plan is used, and the rules that hold starts. Jarvis reads them before every start: a start waits for a free place and for the usage rules. Example: hold all starts above 95 % of a usage window.",
  repositories:
    "Each repository Jarvis works in, with five pages: Setup (the commands and files), Machines, Flows (the steps), Permissions and Models. A value set here wins over My defaults and the built-in default. Example: the checks Jarvis runs on every change.",
  myDefaults:
    "The layer under every repository: the flows, the permission mode, the allowed commands and the Workers' lowest and highest model. A repository uses it where its own layers set no value. Example: Ask for every command in every repository.",
  hosts:
    "The machines Jarvis knows: this computer, its WSL distros and the SSH machines of your ssh config. Agents run only on a ticked machine, and Jarvis installs its helper on a WSL or SSH machine it uses. Example: tick an SSH machine to run agents on a bigger computer.",
  remote:
    "Opens this HUD on your other devices through Tailscale Serve, inside your tailnet only and never through Funnel. Jarvis itself listens only on this computer. Example: your phone pairs once, then reads and answers your cards.",
  about:
    "What is running: the engine's version, the protocol, GitHub's state and the agent tool's usage, and on this computer its updates, data folder and log. Read it when something looks out of date or stuck. Example: engine v0.4.0 with GitHub ok.",
};

/** A section's help, opened under its lead (issue #6). */
export function sectionHelp(id: Exclude<SectionId, "quit">): string {
  return HELP[id];
}

/** A section's lead, the line under its heading. */
export function sectionLead(id: Exclude<SectionId, "quit">): string {
  return LEADS[id];
}

/**
 * Quit's heading and lead, by role: the desktop's Restart the engine and Quit, or a remote tab's
 * sign-out (it cannot quit the desktop). Its rail row's label is the heading.
 */
export function quitHead(role: Role): { title: string; lead: string; help: string } {
  return role === "remote"
    ? {
        title: "Sign out",
        lead: "This browser's way out. It acts at once.",
        help: "Forgets this device's token, which signs this browser out of the Remote HUD. The desktop still lists the device until you revoke it there. Example: sign out of a borrowed laptop.",
      }
    : {
        title: "Quit",
        lead: "The two ways to stop what is running. Each acts at once.",
        help: "Restart the engine picks the workspace up again while the Workers keep running; Quit Jarvis stops the engine and the Remote HUD. Closing the window does not quit. Example: restart the engine after a machine's tools changed.",
      };
}

/** A section's second step's head (S-e): where it is, as its heading, and what to do, as its lead. */
export const STEP_HEADS = {
  "add-ssh": { title: "Machines › Add SSH machine", lead: "Type an alias of your ssh config. Add opens only for the alias whose test passed." },
} as const;

/** The sections with a second step: Machines' Add SSH machine (the Remote HUD's Pair a device went in P6: its QR code shows in place). */
export type StepSection = Extract<SectionId, "hosts">;

/**
 * Whether `section`'s second step shows: its own state holds it `open` and `role` may change the
 * section (a reader has no form to fill), by the section's guard in the registry.
 */
export function stepShows(section: StepSection, open: boolean, role: Role): boolean {
  const guarded = SECTIONS.find((entry) => entry.id === section)?.guarded;
  return open && (guarded === undefined || !isReadOnly(role, guarded));
}

/** Changed from default's lead, and its note under the list. */
export const CHANGED_LEAD = "Every setting that differs from its default, from all sections. Use default puts one back; it is staged like any other change.";
export const CHANGED_NOTE = "Machines are a list, not defaults: they are not shown here.";
