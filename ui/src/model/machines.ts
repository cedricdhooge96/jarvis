/**
 * The machines (user-flow P5, D14: "Machine" in the HUD, the engine's `host`), pure: Settings'
 * Machines section and the GitHub and machine notice (1b §5): the row of each host the snapshot
 * lists, the `hosts.set` list an edit sends (always the whole list, built from the snapshot's saved
 * settings, Ruling T13a), Add SSH machine's test and its state (`SshAdd`, spec §4.7, board 3.10), and
 * the notice the banner slot shows. And the first launch's machine cards (board 3.1): the tick
 * "agents may run here" of each machine and WSL candidate, and Jarvis's own ticks, which the engine
 * proposes (`proposed`, D3, Ruling P5-C6: the HUD restates no machine rule) and only Continue or the
 * user's press sends (P5-R2); this machine's untick proposal (`hosts[].proposed`, P5-C6) until the user
 * ticks it. A card's tool rows are `toolRows.ts`'s. No DOM.
 */
import type { GithubState } from "../protocol/generated/GithubState";
import type { HostCandidate } from "../protocol/generated/HostCandidate";
import type { HostConfig } from "../protocol/generated/HostConfig";
import type { HostName } from "../protocol/generated/HostName";
import type { HostSettings } from "../protocol/generated/HostSettings";
import type { HostState } from "../protocol/generated/HostState";
import type { HostTestResult } from "../protocol/generated/HostTestResult";
import type { HostView } from "../protocol/generated/HostView";
import type { TestStep } from "../protocol/generated/TestStep";
import type { TestStepName } from "../protocol/generated/TestStepName";
import { homePath } from "./connectRepos";
import { roomOf, type RoomLineView } from "./room";
import { clockTime } from "./time";
import { apiKeySet, toolRows, toolsNeedYou, type ToolRowView } from "./toolRows";
import type { Tone } from "./types";

/** What a host's state means (`Tone`): connected, under way, waiting on the user, or down. */
export type HostTone = Extract<Tone, "success" | "progress" | "attention" | "danger">;

/** A tool's path on a host, for Settings' tool paths: null when not found. Its state is the machine card's tool row (`toolRows.ts`). */
export type ToolPath = {
  tool: "claude" | "gh" | "git";
  path: string | null;
};

/**
 * The `PATH` a machine's helper searched for its tools, which its agents and checks run with (issue #24): its
 * folders in order, and a line on where it came from. The line is inactive while it only says so, and needs the user (attention) when the
 * user has to act: Jarvis started from the Dock (launchd's `PATH`) and the shell gave no `PATH` of its own.
 */
export type HostPath = {
  folders: string[];
  note: { text: string; tone: Extract<Tone, "inactive" | "attention"> } | null;
};

/** What the helper's own `PATH` being launchd's means (issue #24): Jarvis started from the Dock, Finder or Spotlight. */
export const STARTED_WITHOUT_SHELL_PATH = "Jarvis started without your shell's PATH";

/** The `PATH` is the interactive shell's: what a check and an agent run with. */
export const PATH_FROM_SHELL = "From your shell: agents and checks run with it.";

/** The `PATH` is the helper's own: the shell gave none (it failed or took too long), or Windows, which has no shell to ask. */
export const PATH_OWN = "Jarvis's own PATH, not your shell's.";

/** A Dock start whose shell gave no `PATH`: the tools on the shell's `PATH` are not found (gold, the user acts). */
export const NO_SHELL_PATH_LINE = `${STARTED_WITHOUT_SHELL_PATH}, and your shell gave none: set the claude and gh paths in Settings, Machines, or start Jarvis from a terminal.`;

/** The probe's `PATH` and where it came from (issue #24); null before the first probe or from a helper that sends none. */
function hostPath({ probe }: HostView): HostPath | null {
  if (probe === null || probe.path === undefined || probe.path.length === 0) {
    return null;
  }
  const started = probe.startedWithoutShellPath === true;
  const note = ((): HostPath["note"] => {
    switch (probe.pathFrom) {
      case "shell":
        return { text: started ? `${STARTED_WITHOUT_SHELL_PATH}: it uses the one your shell gives.` : PATH_FROM_SHELL, tone: "inactive" };
      case "own":
        return started ? { text: NO_SHELL_PATH_LINE, tone: "attention" } : { text: PATH_OWN, tone: "inactive" };
      case undefined:
        return null;
    }
  })();
  return { folders: probe.path, note };
}

/** The card's gold line (issue #24): a Dock start whose shell gave no `PATH`. */
function pathLine(view: HostView): string | null {
  return hostPath(view)?.note?.tone === "attention" ? NO_SHELL_PATH_LINE : null;
}

export type RootRow = {
  path: string;
  /** The last scan looked for it and it is not there; a root the scan has not seen has no mark. */
  notFound: boolean;
};

export type UnusedClone = { repo: string; path: string; text: string };

export type HostRow = {
  name: HostName;
  /** Its kind's word, as its chip shows it: the name already says the distro or the alias. */
  kind: HostView["kind"]["type"];
  /** Every host but the `local` one. */
  removable: boolean;
  /** Where its connection is, in a few words, and why, when the host says. */
  state: { text: string; tone: HostTone; reason: string | null };
  /** It is unreachable or its helper is out of date: the user has to look. */
  needsYou: boolean;
  /** It is down: unreachable (`hostDown`, parity N1). */
  down: boolean;
  /** It is ticked and a tool row asks the user to act, or shows another GitHub account (board 3.9's NEEDS YOU). */
  toolsNeedYou: boolean;
  /** Each tool's path; empty before the first probe. */
  tools: ToolPath[];
  /** The `PATH` the helper searched and where it came from (issue #24); null before the first probe, or from a helper that sends none. */
  path: HostPath | null;
  /** The saved clone folders, in order. */
  roots: RootRow[];
  /** Where a clone goes: the engine's own answer (`HostView.cloneFolder`, P5-R24), null before its probe. */
  cloneFolder: string | null;
  /** "<n> clones found"; null before the first scan. */
  clonesFound: string | null;
  /** The clones of repositories an earlier host holds (the first host in order wins, 1b §1). */
  unused: UnusedClone[];
  /** The saved overrides, blank for the tool on `PATH`. */
  claudePath: string;
  ghPath: string;
  /** The saved QA address (spec §4.8), blank for none. */
  qaAddress: string;
};

/** A notice the banner slot shows from a live fact: GitHub's state or a host's. */
export type LiveNotice = { text: string; tone: "attention" | "danger" };

/**
 * Why a host's helper is out of date, as a sentence. The engine's `helper` is the build it found
 * (its version, with its protocol when that differs: "0.3.1", "0.3.1 (protocol 3)"), "not
 * installed", or why it has none ("this build did not run on this host; Rescan tries it again").
 */
function outOfDateReason(helper: string): string {
  if (helper === "not installed") {
    return "the host's helper is not installed";
  }
  return /^\d/.test(helper) ? `the host's helper is version ${helper}, not this engine's` : helper;
}

function stateLine(state: HostState): HostRow["state"] {
  switch (state.type) {
    case "connecting":
      return { text: "connecting", tone: "progress", reason: null };
    case "ok":
      return { text: "connected", tone: "success", reason: null };
    case "unreachable":
      // Parity N1: board 3.9's MACHINE DOWN, the word the rail and the section's line use too.
      return { text: `machine down since ${clockTime(state.since)}`, tone: "danger", reason: state.reason };
    case "out-of-date":
      return { text: "helper out of date", tone: "attention", reason: outOfDateReason(state.helper) };
  }
}

function toolPaths({ probe }: HostView): ToolPath[] {
  if (probe === null) {
    return [];
  }
  return [
    { tool: "claude", path: probe.claude?.path ?? null },
    { tool: "gh", path: probe.gh?.path ?? null },
    { tool: "git", path: probe.git?.path ?? null },
  ];
}

/** A repository's name as GitHub compares it: equal when the two differ only in ASCII case (`RepoName`). */
function repoKey(repo: string): string {
  return repo.replace(/[A-Z]/g, (letter) => letter.toLowerCase());
}

/**
 * Whether the host's scan has reported: it names the roots it looked at, or clones. A connected
 * host whose first scan has not come back yet has neither.
 */
function hasScanned(view: HostView): boolean {
  return view.cloneRoots.length > 0 || view.clones.length > 0;
}

/** Whether the host needs the user: it is unreachable or its helper is out of date. Settings' Hosts row and each card read this one rule. */
export function hostNeedsYou({ state }: HostView): boolean {
  return state.type === "unreachable" || state.type === "out-of-date";
}

/**
 * Whether the machine is down: unreachable (the engine's MACHINE DOWN counts only `unreachable`, `takes_starts`; an
 * out-of-date helper is the user's to act on). The rail, the section's line and the card read this one rule (N1).
 */
export function hostDown({ state }: Pick<HostView, "state">): boolean {
  return state.type === "unreachable";
}

/** One row per host, in the user's order. */
export function hostRows(hosts: readonly HostView[]): HostRow[] {
  // The first host holding each repository, in order.
  const holders = new Map<string, HostName>();
  return hosts.map((view) => {
    const unused: UnusedClone[] = [];
    for (const clone of view.clones) {
      const key = repoKey(clone.repo);
      const holder = holders.get(key);
      if (holder === undefined) {
        holders.set(key, view.name);
      } else if (holder !== view.name) {
        unused.push({ repo: clone.repo, path: clone.path, text: `unused: ${holder} has it` });
      }
    }
    const scanned = new Map(view.cloneRoots.map((root) => [root.path, root.found]));
    const count = view.clones.length;
    return {
      name: view.name,
      kind: view.kind.type,
      removable: view.kind.type !== "local",
      state: stateLine(view.state),
      needsYou: hostNeedsYou(view),
      down: hostDown(view),
      toolsNeedYou: toolsNeedYou(view),
      tools: toolPaths(view),
      path: hostPath(view),
      roots: view.settings.cloneRoots.map((path) => ({ path, notFound: scanned.get(path) === false })),
      // P5-R36: `~/…` inside the machine's home, as board 3.9 writes it.
      cloneFolder: view.cloneFolder === null ? null : homePath(view.cloneFolder, view.probe?.home ?? null),
      clonesFound: hasScanned(view) ? `${count} ${count === 1 ? "clone" : "clones"} found` : null,
      unused,
      claudePath: view.settings.claudePath ?? "",
      ghPath: view.settings.ghPath ?? "",
      qaAddress: view.settings.qaAddress ?? "",
    };
  });
}

/**
 * Which host cards are open (Settings' Hosts): each card's open or shut by host name, and the hosts
 * that needed the user when last seen. A card opens when its host is the only one at the start, and
 * each time its host comes to need the user; else only its toggle moves it, so a fix that makes the
 * host probe again shuts nothing, and a card shut while its host still needs the user stays shut.
 */
export type HostCards = { open: ReadonlyMap<HostName, boolean>; needing: ReadonlySet<HostName> };

/** The cards as the section first shows `rows`: the only host open, and each host that needs the user. */
export function hostCardsAt(rows: readonly HostRow[]): HostCards {
  const sole = rows.length === 1 ? rows[0]?.name : undefined;
  return hostCardsAfter({ open: new Map(sole === undefined ? [] : [[sole, true]]), needing: new Set() }, rows);
}

/** The cards once `rows` show: each host that has come to need the user opens. The same object when nothing changed. */
export function hostCardsAfter(cards: HostCards, rows: readonly HostRow[]): HostCards {
  const needing = rows.flatMap((row) => (row.needsYou ? [row.name] : []));
  if (needing.length === cards.needing.size && needing.every((name) => cards.needing.has(name))) {
    return cards;
  }
  const fresh = needing.filter((name) => !cards.needing.has(name));
  return { open: new Map([...cards.open, ...fresh.map((name): [HostName, boolean] => [name, true])]), needing: new Set(needing) };
}

/**
 * What the Hosts section says first when hosts need the user, under its lead: how many and which,
 * and the first one, whose card its link shows; null while all are well.
 */
export function hostsNeedingYou(rows: readonly HostRow[]): { text: string; first: HostName; tone: "danger" | "attention" } | null {
  // Board 0.1, P5-R31, parity N1: a machine that is down is red and down; "needs you" is only gold (an out-of-date
  // helper, a tool row that asks the user to act).
  const down = rows.filter((row) => row.down).map((row) => row.name);
  const names = rows.filter((row) => !row.down && (row.needsYou || row.toolsNeedYou)).map((row) => row.name);
  if (down.length > 0) {
    // Re-review 2 M5: a machine that needs the user stays named beside the ones that are down.
    const also = names.length === 0 ? "" : `; ${names.length} ${names.length === 1 ? "needs" : "need"} you: ${names.join(", ")}`;
    return { text: `${down.length} ${down.length === 1 ? "machine is" : "machines are"} down: ${down.join(", ")}${also}`, first: down[0]!, tone: "danger" };
  }
  const [first] = names;
  if (first === undefined) {
    return null;
  }
  return { text: `${names.length} ${names.length === 1 ? "machine needs" : "machines need"} you: ${names.join(", ")}`, first, tone: "attention" };
}

/** The cards after a press of `name`'s toggle. */
export function toggledCard(cards: HostCards, name: HostName): HostCards {
  return { ...cards, open: new Map([...cards.open, [name, !isCardOpen(cards, name)]]) };
}

export function isCardOpen({ open }: HostCards, name: HostName): boolean {
  return open.get(name) ?? false;
}

/** The whole list as the snapshot has it: what every `hosts.set` starts from. */
export function configsOf(hosts: readonly HostView[]): HostConfig[] {
  return hosts.map(({ name, kind, settings }) => ({ name, kind, settings }));
}

function sameKind(left: HostConfig["kind"], right: HostConfig["kind"]): boolean {
  switch (left.type) {
    case "local":
      return right.type === "local";
    case "wsl":
      return right.type === "wsl" && right.distro === left.distro;
    case "ssh":
      return right.type === "ssh" && right.alias === left.alias;
  }
}

function sameSettings(left: HostSettings, right: HostSettings): boolean {
  return (
    left.claudePath === right.claudePath &&
    left.ghPath === right.ghPath &&
    left.qaAddress === right.qaAddress &&
    left.agentsAtOnce === right.agentsAtOnce &&
    (left.buildsAtOnce ?? null) === (right.buildsAtOnce ?? null) &&
    (left.callsAtOnce ?? DEFAULT_CALLS_AT_ONCE) === (right.callsAtOnce ?? DEFAULT_CALLS_AT_ONCE) &&
    left.agents === right.agents &&
    left.cloneRoots.length === right.cloneRoots.length &&
    left.cloneRoots.every((root, index) => root === right.cloneRoots[index])
  );
}

/** Whether two lists hold the same hosts in the same order, with the same kinds and settings. */
export function sameConfigs(left: readonly HostConfig[], right: readonly HostConfig[]): boolean {
  return (
    left.length === right.length &&
    left.every((config, index) => {
      const other = right[index];
      return other !== undefined && config.name === other.name && sameKind(config.kind, other.kind) && sameSettings(config.settings, other.settings);
    })
  );
}

/** `list` with the host `name`'s settings changed by `change`. */
export function withSettings(list: readonly HostConfig[], name: HostName, change: Partial<HostSettings>): HostConfig[] {
  return list.map((config) => (config.name === name ? { ...config, settings: { ...config.settings, ...change } } : config));
}

/** `list` with the host `name` one place up (`-1`) or down (`1`); unchanged at either end. */
export function moved(list: readonly HostConfig[], name: HostName, by: -1 | 1): HostConfig[] {
  const from = list.findIndex((config) => config.name === name);
  const to = from + by;
  const next = [...list];
  const [here, there] = [list[from], list[to]];
  if (from < 0 || here === undefined || there === undefined) {
    return next;
  }
  next[from] = there;
  next[to] = here;
  return next;
}

/** `list` without the host `name`. */
export function without(list: readonly HostConfig[], name: HostName): HostConfig[] {
  return list.filter((config) => config.name !== name);
}

/** Model calls at once on a machine an older engine sent no value for (the engine's `DEFAULT_CALLS_AT_ONCE`). */
const DEFAULT_CALLS_AT_ONCE = 4;

/** Auto's number of builds at once before the engine read the machine's memory (the engine's `AUTO_BUILDS_UNREAD`). */
const AUTO_BUILDS_UNREAD = 2;

/** A new host's settings: no overrides, no clone folders, no QA address; builds at once Auto, model calls at once 4. */
export const NO_SETTINGS: HostSettings = { claudePath: null, ghPath: null, cloneRoots: [], qaAddress: null, agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: DEFAULT_CALLS_AT_ONCE };

/** `list` with the WSL `distro` added last, named after it, with no settings. */
export function withDistro(list: readonly HostConfig[], distro: string): HostConfig[] {
  return [...list, { name: distro, kind: { type: "wsl", distro }, settings: NO_SETTINGS }];
}

/** `list` with the SSH `alias` added last, named after it, with no settings. */
export function withSsh(list: readonly HostConfig[], alias: string): HostConfig[] {
  return [...list, { name: alias, kind: { type: "ssh", alias }, settings: NO_SETTINGS }];
}

/** The detected distros that no host runs in yet. */
export function addableDistros(hosts: readonly HostView[], candidates: readonly HostCandidate[]): HostCandidate[] {
  const taken = new Set(hosts.flatMap(({ kind }) => (kind.type === "wsl" ? [kind.distro] : [])));
  return candidates.filter((candidate) => !taken.has(candidate.distro));
}

/** An override field's text as the setting: blank means the tool on `PATH`. */
export function overrideOf(text: string): string | null {
  const trimmed = text.trim();
  return trimmed === "" ? null : trimmed;
}

/** One step of a host's test connection (spec §4.7), as Add SSH machine shows it: its name, then how it went and what it found, in its tone. */
export type TestStepRow = { step: TestStepName; name: string; status: "ok" | "warning" | "failed"; detail: string; tone: HostTone };

/**
 * Each step's name on the engine's typed step (parity M2), in boards 3.9's and 3.10's words but one: the boards say
 * "platform", and the HUD says "system", its one word for what a machine runs (P5-R25, P5-R35; the acceptance record
 * names the difference).
 */
const STEP_NAMES: Readonly<Record<TestStepName, string>> = {
  reach: "reach",
  platform: "system",
  helper: "helper",
  clock: "clock",
  claude: "agent tool",
  gh: "code host",
  logins: "sign-ins",
  clones: "clones",
};

/** Board 3.10's second sentence under a test that passed. */
export const TEST_PASSED_NEXT = "Jarvis clones a repository when you tie it to this machine.";

/**
 * What Add SSH machine shows of a test's answer; a refused or failed send has `reasons`, and no steps. `at`: when the
 * answer came (the HUD's clock, an ISO time), which board 3.9's box head shows.
 */
export type SshTestAnswer = { passed: boolean; steps: TestStepRow[]; reasons: string[]; at?: string };

/** Whether a passed test says board 3.10's second sentence: only when its clones step warns (no clones found; N4). */
export function saysItClones(answer: SshTestAnswer): boolean {
  return answer.passed && answer.steps.some((row) => row.step === "clones" && row.status === "warning");
}

function testStepRow({ step, ok, warn, detail }: TestStep): TestStepRow {
  const name = STEP_NAMES[step];
  if (ok) {
    return { step, name, status: "ok", detail, tone: "success" };
  }
  return warn ? { step, name, status: "warning", detail, tone: "attention" } : { step, name, status: "failed", detail, tone: "danger" };
}

/**
 * A test's verdict: green "Passed." with no warning; gold "Passed with 2 warnings: …" naming each
 * (a tool, a login or clones missing keep no host out); red when it did not pass.
 */
export function testVerdict(answer: SshTestAnswer, alias: string): { text: string; tone: HostTone } {
  if (!answer.passed) {
    return { text: `The test of ${alias} did not pass.`, tone: "danger" };
  }
  const warnings = answer.steps.filter((row) => row.status === "warning").map((row) => row.detail);
  if (warnings.length === 0) {
    return { text: "Passed.", tone: "success" };
  }
  return { text: `Passed with ${warnings.length} ${warnings.length === 1 ? "warning" : "warnings"}: ${warnings.join("; ")}.`, tone: "attention" };
}

/** A `host.test` reply's result: `passed` is the engine's, so the HUD does not restate the rule. */
export function testAnswerOf({ steps, passed }: HostTestResult): SshTestAnswer {
  return { passed, steps: steps.map(testStepRow), reasons: [] };
}

/** A test the engine refused or never answered. */
export function refusedTest(reasons: string[]): SshTestAnswer {
  return { passed: false, steps: [], reasons };
}

/**
 * Add SSH machine: the field's text, the tests in flight, and the one answer that can open Add. A
 * test takes up to 600 s (a first upload), so the user may edit the alias and test another
 * meanwhile. An edit ends what the earlier test can do to Add for good, so Add opens only for the
 * alias the field held, unedited, from the press of Test to its answer (spec §4.7).
 */
export type SshAdd = {
  text: string;
  /** The aliases whose test has not answered: each shows Test working, and takes no second. */
  testing: readonly string[];
  /** The test whose answer counts: none once the field was edited. */
  awaited: number | null;
  answer: SshTestAnswer | null;
  /** A `hosts.set` with this alias is in flight: the field holds still, and Add sends no second. */
  adding: boolean;
};

export const NO_SSH_ADD: SshAdd = { text: "", testing: [], awaited: null, answer: null, adding: false };

export type SshAddEvent =
  | { kind: "edited"; text: string }
  | { kind: "test-started"; run: number }
  | { kind: "test-answered"; run: number; alias: string; answer: SshTestAnswer }
  | { kind: "add-started" }
  | { kind: "add-refused" }
  | { kind: "added" }
  /** The step was left (Cancel, or Settings closed): what it held goes, and a late answer counts for nothing. */
  | { kind: "cancelled" };

/** The alias the field holds: what Test and Add send. */
export function aliasOf({ text }: SshAdd): string {
  return text.trim();
}

/** Whether the field's alias has a test in flight. */
export function isTesting(add: SshAdd): boolean {
  return add.testing.includes(aliasOf(add));
}

/** Whether Add is open: the field's alias passed its test, and no edit came since. */
export function mayAdd({ answer }: SshAdd): boolean {
  return answer?.passed === true;
}

/** Add SSH machine after `event`. */
export function sshAddAfter(add: SshAdd, event: SshAddEvent): SshAdd {
  switch (event.kind) {
    case "edited":
      return add.adding ? add : { ...add, text: event.text, awaited: null, answer: null };
    case "test-started":
      return { ...add, testing: [...add.testing, aliasOf(add)], awaited: event.run, answer: null };
    case "test-answered": {
      const testing = add.testing.filter((alias) => alias !== event.alias);
      return add.awaited === event.run ? { ...add, testing, awaited: null, answer: event.answer } : { ...add, testing };
    }
    case "add-started":
      return { ...add, adding: true };
    case "add-refused":
      return { ...add, adding: false };
    case "added":
      return { ...add, text: "", awaited: null, answer: null, adding: false };
    case "cancelled":
      return NO_SSH_ADD;
  }
}

/** GitHub's tone per state: the banner's notice and About's fact read this one rule. */
const GITHUB_TONES = { ok: "success", limited: "attention", unreachable: "danger" } as const satisfies Record<GithubState["state"], Tone>;

/** The tone of GitHub in `state`: ok success, limited attention, unreachable danger. */
export function githubTone<State extends GithubState["state"]>(state: State): (typeof GITHUB_TONES)[State] {
  return GITHUB_TONES[state];
}

/**
 * What the banner slot says of GitHub and the hosts: a rate limit, then GitHub unreachable,
 * then the first host in order that is unreachable while the live Run waits for it (`awaited`:
 * a rating needs its clone, or the start step's login wait is held by it); null while all go
 * through. A host the Run does not wait for shows its state in Settings only.
 */
export function liveNotice(github: GithubState, hosts: readonly HostView[]): LiveNotice | null {
  if (github.state === "limited") {
    return { text: `GitHub rate-limited until ${clockTime(github.until)}`, tone: githubTone("limited") };
  }
  if (github.state === "unreachable") {
    return { text: `GitHub unreachable since ${clockTime(github.since)}: ${github.reason}`, tone: githubTone("unreachable") };
  }
  for (const { name, state, awaited } of hosts) {
    if (state.type === "unreachable" && awaited) {
      // Re-review 2: the cards' word, "down", not the old "Host … unreachable".
      return { text: `Machine ${name} is down since ${clockTime(state.since)}`, tone: "danger" };
    }
  }
  return null;
}

/** The tick's words on every machine card (board 3.1, D4). */
export const AGENTS_MAY_RUN_HERE = "agents may run here";

/** Under a card nobody ticked (board 3.1): a look is not a change (D3). */
export const NOTHING_INSTALLED = "Not ticked: nothing is installed here.";

/** Board 3.9's line on Settings' unticked local machine (P5-R29): Jarvis itself runs there. */
export const JARVIS_RUNS_HERE = "Jarvis runs here. No agents run here, so Jarvis installs nothing here.";

/** A candidate's one fact before Continue (P5-R2): the look found it, nothing ran there. */
export const CLAUDE_CODE_FOUND = "Claude Code found";

/** What Test and add does to an ssh machine, said before the press (P5-R2: the helper is named before it goes there). */
export const SSH_HELPER_LINE = "Test and add puts Jarvis's helper on that machine (one file in your home folder there). It installs nothing else.";

/** What a tick on a WSL distro does, said on its card before the tick (D3, P5-R2). */
export function helperLine(distro: string): string {
  return `Jarvis puts its helper in ${distro} (one file in your home folder there). It installs nothing else.`;
}

/** What the untick of a WSL or SSH machine does, under its question (D3, D4: the untick removes the machine). */
export function untickDetail(name: string): string {
  // Task 2 built the delete (D3, P5-R2): an untick removes the helper's file.
  return `Jarvis stops its helper in ${name} and removes the helper file there. Agents no longer run there.`;
}

/**
 * A WSL distro as the snapshot offers it, with the engine's proposal (`proposed`, D3: Jarvis's own tick where its
 * look found an agent tool; Ruling P5-C6, Task 2's fix round). Absent before those bindings: no proposal.
 */

/**
 * The first launch's staged picks: the proposed candidates the user unticked (`declined`, never sent, P5-R2), and the
 * listed machines whose untick proposal the user overrode with their own tick (`taken`: board 3.1's This PC, which
 * Jarvis proposes unticked when its probe found no agent tool, P5-C6).
 */
export type Picks = { declined: ReadonlySet<string>; taken: ReadonlySet<HostName> };

export const NO_PICKS: Picks = { declined: new Set(), taken: new Set() };

/** A first-launch card: a machine (a host), or a WSL distro no machine runs in (a candidate, no host until a tick or Continue adds it). */
export type MachineCard =
  | {
      kind: "host";
      /** The host's name. */
      name: HostName;
      /** Its kind and its distro or alias beside the name: the wire names no system yet. */
      platform: string;
      /** Its tick as shown: the stored `settings.agents`, less Jarvis's untick proposal the user did not override. */
      ticked: boolean;
      /** The local machine stays listed unticked; a WSL or SSH machine's untick removes it (D4). */
      removable: boolean;
      /** Its tool rows (boards 3.3, 3.9), with presses only while it is ticked; null before the first probe. */
      tools: ToolRowView[] | null;
      /** D16: the probe found an API key in its shell (board 3.3's gold line). */
      apiKey: boolean;
      /** Issue #24: Jarvis started from the Dock and the shell gave no `PATH`, as a gold line like D16's; null otherwise. */
      pathLine: string | null;
      agentsAtOnce: number;
      /** Bounded resources (board 3.9): builds at once, null for Auto; Auto's number now; model calls at once. */
      buildsAtOnce: number | null;
      buildsAuto: number;
      callsAtOnce: number;
      lines: string[];
      /** Its room line in Settings (board 3.9: every machine, ticked or not); none on the first launch. */
      room: RoomLineView | null;
    }
  | {
      kind: "candidate";
      name: string;
      platform: string;
      /** The engine's proposal, less the user's untick of it. */
      ticked: boolean;
      /** Jarvis's own tick (board 3.1's "Found by Jarvis"). */
      proposed: boolean;
      found: string | null;
      lines: string[];
    };

/** The machine's kind beside its name, with its distro or alias only where the name is not already that (board 3.1: "WSL · Ubuntu-24.04" once). */
function platformOf(view: HostView): string {
  const { name, kind } = view;
  switch (kind.type) {
    case "local":
      // P5-R25: the engine's word for its system (boards 3.1, 3.2: "This PC · Windows 11"); nothing before its hello.
      return view.system ?? "";
    case "wsl":
      return kind.distro === name ? "WSL" : `WSL · ${kind.distro}`;
    case "ssh":
      return kind.alias === name ? "SSH" : `SSH · ${kind.alias}`;
  }
}

/** What the local machine is called in the lead, by its system (P5-R25, boards 3.1 and 3.2). */
const THIS: Readonly<Record<string, string>> = { Windows: "this PC", macOS: "this Mac" };

/** Board 3.1's lead under its heading: "Jarvis runs on this PC." on Windows, "this Mac" on macOS, else "this machine". */
export function machinesLead(hosts: readonly Pick<HostView, "kind" | "system">[]): string {
  const system = hosts.find((host) => host.kind.type === "local")?.system;
  return `Jarvis runs on ${(system === undefined ? undefined : THIS[system]) ?? "this machine"}. Agents run only on the machines you tick.`;
}

/** The distros the engine proposed (D3), less the ones the user unticked: no hosts until Continue or the user's tick. */
export function proposedDistros(hosts: readonly HostView[], candidates: readonly HostCandidate[], picks: Picks): string[] {
  const proposed = new Set(candidates.flatMap((candidate) => (candidate.proposed === true ? [candidate.distro] : [])));
  return addableDistros(hosts, candidates).flatMap(({ distro }) => (proposed.has(distro) && !picks.declined.has(distro) ? [distro] : []));
}

/**
 * A listed machine's tick on the first launch: its stored tick, unless Jarvis proposes it unticked (P5-C6: the local
 * machine with no agent tool) and the user did not tick it themselves.
 */
export function shownTick(view: HostView, picks: Picks): boolean {
  return view.settings.agents && (view.proposed !== false || picks.taken.has(view.name));
}

/** `rows` of `view`, each found row dimmed (`off`) while the machine is down (P5-R37). */
function dimmedWhenDown(view: HostView, rows: ToolRowView[] | null): ToolRowView[] | null {
  return rows !== null && hostDown(view) ? rows.map((row) => (row.tone === "found" ? { ...row, tone: "off" } : row)) : rows;
}

/**
 * A machine's card: its tick as `ticked` says, its tool rows (presses only on a ticked machine where `act`), its lines.
 * Unticked, board 3.1's line on the first launch; in Settings (`screen`), the local machine says board 3.9's
 * "Jarvis runs here" (P5-R29), and its rows stay: they show what a tick would find (D3); and in Settings every machine
 * has its room line (board 3.9, bounded resources: `roomOf`, the same line as the resource panel's).
 */
export function hostCard(view: HostView, ticked: boolean, act: boolean, why: string | null = null, screen: "firstLaunch" | "settings" = "firstLaunch"): MachineCard {
  const unticked = screen === "settings" && view.kind.type === "local" ? JARVIS_RUNS_HERE : NOTHING_INSTALLED;
  return {
    kind: "host",
    name: view.name,
    platform: platformOf(view),
    ticked,
    removable: view.kind.type !== "local",
    // P5-R37: a down machine's rows are its last facts, not today's: dimmed as an unticked card's (no green ✓).
    tools: dimmedWhenDown(view, toolRows(view, ticked && act)),
    apiKey: apiKeySet(view),
    pathLine: pathLine(view),
    agentsAtOnce: view.settings.agentsAtOnce,
    // An older engine sends neither: Auto with its number before a read, and 4 model calls.
    buildsAtOnce: view.settings.buildsAtOnce ?? null,
    buildsAuto: view.buildsAuto ?? AUTO_BUILDS_UNREAD,
    callsAtOnce: view.settings.callsAtOnce ?? DEFAULT_CALLS_AT_ONCE,
    lines: ticked ? [] : why === null ? [unticked] : [why, unticked],
    room: screen === "settings" ? roomOf(view.room, view.name) : null,
  };
}

/** The first launch's cards: each machine in the user's order, then each WSL distro no machine runs in. */
export function machineCards(hosts: readonly HostView[], candidates: readonly HostCandidate[], picks: Picks): MachineCard[] {
  const ticked = new Set(proposedDistros(hosts, candidates, picks));
  // The first launch is the desktop's (D2): a ticked machine's rows take presses.
  const machines = hosts.map((view) => {
    const on = shownTick(view, picks);
    return hostCard(view, on, true, !on && view.proposed === false ? (view.proposedWhy ?? null) : null);
  });
  const proposals = new Set(candidates.flatMap((candidate) => (candidate.proposed === true ? [candidate.distro] : [])));
  const distros = addableDistros(hosts, candidates).map(({ distro, hasClaude }): MachineCard => {
    const on = ticked.has(distro);
    return {
      kind: "candidate",
      name: distro,
      platform: "WSL",
      ticked: on,
      proposed: on && proposals.has(distro),
      found: hasClaude ? CLAUDE_CODE_FOUND : null,
      lines: on ? [helperLine(distro)] : [NOTHING_INSTALLED, helperLine(distro)],
    };
  });
  return [...machines, ...distros];
}

/**
 * The list Continue sends (`hosts.set`): the snapshot's, with each proposed candidate added and each machine Jarvis
 * proposes unticked (and the user did not tick) stored unticked; null when it changes nothing, so Continue sends nothing.
 */
export function continueList(hosts: readonly HostView[], candidates: readonly HostCandidate[], picks: Picks): HostConfig[] | null {
  const distros = proposedDistros(hosts, candidates, picks);
  const unticked = hosts.filter((view) => view.settings.agents && !shownTick(view, picks)).map((view) => view.name);
  if (distros.length === 0 && unticked.length === 0) {
    return null;
  }
  const off = unticked.reduce<HostConfig[]>((list, name) => withSettings(list, name, { agents: false }), configsOf(hosts));
  return distros.reduce<HostConfig[]>((list, distro) => withDistro(list, distro), off);
}

/** No machine and no candidate has an agent tool (D17, board 1.1): the probes' facts; false before the first probe, as nothing is known yet. */
export function noAgentToolAnywhere(hosts: readonly HostView[], candidates: readonly HostCandidate[]): boolean {
  return hosts.every((view) => view.probe !== null && view.probe.claude === null) && !candidates.some((candidate) => candidate.hasClaude);
}
