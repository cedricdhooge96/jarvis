/**
 * The first launch's Repositories screen (user-flow P5, board 3.4, D11, D12, P5-R11): the clones the machines' scans
 * found of repositories not connected yet, and the rows the user adds (a pasted link, a pick from GitHub). Each row
 * is the user's to tick: nothing starts ticked but a row the user added, and a machine's tick ticks its row. A row's
 * machine ticks are its Tie, in the order the user ticked them (`ties.ts`). Continue connects each ticked row with one
 * `repoSetup` doc; the clone on a tied machine that lacks it, and the trust entry, are the engine's (D11, D12). Only
 * the ticked machines take a tick: nothing goes to a machine that is not ticked (spec §5.3). Pure.
 */
import type { HostView } from "../protocol/generated/HostView";
import type { RepoView } from "../protocol/generated/RepoView";
import { isRepoName, issueRefOf } from "./addWork";
import { repoView } from "./setups";
import { ticked } from "./ties";

/** A repository found on the machines: each machine that holds its clone, and where. */
export type FoundRepo = { repo: string; holders: { machine: string; path: string }[] };

/** The clones of repositories that are not connected, by repository (sorted), each with every machine that holds it. */
export function foundRepos(hosts: readonly Pick<HostView, "name" | "clones">[], repos: readonly RepoView[]): FoundRepo[] {
  const found = new Map<string, FoundRepo>();
  for (const host of hosts) {
    for (const clone of host.clones) {
      if (repoView(repos, clone.repo) !== null) {
        continue;
      }
      const key = clone.repo.toLowerCase();
      const entry = found.get(key) ?? { repo: clone.repo, holders: [] };
      if (!entry.holders.some((holder) => holder.machine === host.name)) {
        entry.holders.push({ machine: host.name, path: clone.path });
      }
      found.set(key, entry);
    }
  }
  return [...found.values()].toSorted((left, right) => left.repo.localeCompare(right.repo));
}

/**
 * Where Jarvis clones a repository on `host` (D11, P5-R23): the engine's own answer (`HostView.cloneFolder`, P5-R24),
 * which the HUD never restates; null until the machine's probe named its home folder.
 */
export function cloneFolderOf(host: Pick<HostView, "cloneFolder">): string | null {
  return host.cloneFolder;
}

/**
 * `path` as the boards write it (P5-R36): inside the machine's home folder `home`, `~` and the rest (matched on a path
 * boundary, so `/home/developer` is not under `/home/dev`); any other path in full.
 */
export function homePath(path: string, home: string | null): string {
  if (home === null || home === "") {
    return path;
  }
  const base = home.endsWith("/") ? home.slice(0, -1) : home;
  if (path === base) {
    return "~";
  }
  return path.startsWith(`${base}/`) ? `~${path.slice(base.length)}` : path;
}

/** [`homePath`] the other way: a typed `~` or `~/…` as the path under `home`; any other text as it is. */
export function fromHomePath(text: string, home: string | null): string {
  if (home === null || home === "" || !(text === "~" || text.startsWith("~/"))) {
    return text;
  }
  return `${home.endsWith("/") ? home.slice(0, -1) : home}${text.slice(1)}`;
}

/** The words of a clone folder: the folder (`~/…` inside the home, P5-R36), or what it is before the engine knows it. */
export function cloneFolderWords(host: Pick<HostView, "cloneFolder" | "probe">): string {
  const folder = cloneFolderOf(host);
  return folder === null ? "its first clone folder" : homePath(folder, host.probe?.home ?? null);
}

/** One machine's tick on a repository's row: its name, whether it is ticked, and the line for a machine without the clone. */
export type MachineChip = { machine: string; ticked: boolean; note: string | null };

/** A machine without the clone where nothing will be cloned (P5-R33's HUD words). */
export const NOT_ON_THIS_MACHINE = "not on this machine";

/**
 * The ticked machines as a row's chips, `tie` the ones ticked (P5-R32, P5-R33): a machine with no clone says Jarvis
 * clones it, and where, only where the engine will clone: a tied machine, or with no chip ticked and no clone on any
 * machine the one machine the engine names (`clonesOn`, the snapshot's `firstLaunch.clonesOn`); else "not on this
 * machine".
 */
export function chipsOf(holders: FoundRepo["holders"], hosts: readonly Pick<HostView, "name" | "settings" | "cloneFolder" | "probe">[], tie: readonly string[], clonesOn: string | null): MachineChip[] {
  return hosts
    .filter((host) => host.settings.agents)
    .map((host) => {
      const on = tie.includes(host.name);
      const holds = holders.some((holder) => holder.machine === host.name);
      const clones = on || (tie.length === 0 && holders.length === 0 && host.name === clonesOn);
      return { machine: host.name, ticked: on, note: holds ? null : clones ? `no clone: Jarvis clones it into ${cloneFolderWords(host)}` : NOT_ON_THIS_MACHINE };
    });
}

/**
 * The machines Continue will clone on, in the order met (P5-R32, P5-R33): for each ticked row, each machine of its Tie
 * without the clone; for a ticked row with no chip (the Tie All) and no clone on any machine, the engine's one machine
 * (`clonesOn`). Board 3.4's clone-folder line shows for these only: a line for a machine that clones nothing is untrue.
 */
export function cloneMachines(rows: readonly ConnectRow[], clonesOn: string | null): string[] {
  const machines = rows
    .filter((row) => row.ticked)
    .flatMap((row) => {
      if (row.machines.length > 0) {
        return row.machines.filter((machine) => !row.holders.some((holder) => holder.machine === machine));
      }
      return row.holders.length === 0 && clonesOn !== null ? [clonesOn] : [];
    });
  return [...new Set(machines)];
}

/** The user's picks on the screen, by repository: its tick, and its machines in the order ticked. */
export type RepoPick = { ticked: boolean; machines: readonly string[] };
export type RepoPicks = ReadonlyMap<string, RepoPick>;
export const NO_REPO_PICKS: RepoPicks = new Map();

const UNPICKED: RepoPick = { ticked: false, machines: [] };

/** `picks` with `repo`'s tick set; its machines kept, so a tick again brings them back. */
export function picked(picks: RepoPicks, repo: string, on: boolean): RepoPicks {
  return new Map(picks).set(repo, { ...(picks.get(repo) ?? UNPICKED), ticked: on });
}

/** `picks` with `machine` ticked on `repo`'s row (which ticks the row: the user's act) or unticked. */
export function tiedOn(picks: RepoPicks, repo: string, machine: string, on: boolean): RepoPicks {
  const was = picks.get(repo) ?? UNPICKED;
  return new Map(picks).set(repo, { ticked: was.ticked || on, machines: ticked(was.machines, machine, on) });
}

/** `picks` with a row the user added (a pasted link, a pick from GitHub): ticked, as the user's own act. */
export function withRow(picks: RepoPicks, repo: string): RepoPicks {
  return picked(picks, repo, true);
}

/** A row of the screen: a found repository, or one the user added, with the user's pick. */
export type ConnectRow = FoundRepo & RepoPick & { added: boolean };

/**
 * The rows: the found ones, then those the user added that no machine holds, in the order added. A repository the
 * snapshot shows connected is no row, whatever was picked for it (a connect that went through while another was
 * refused): it shows once, as connected, and Continue sends no second doc for it.
 */
export function connectRows(found: readonly FoundRepo[], picks: RepoPicks, repos: readonly RepoView[]): ConnectRow[] {
  const connected = (repo: string) => repoView(repos, repo) !== null;
  const known = new Set(found.map((each) => each.repo.toLowerCase()));
  const own = [...picks.keys()].filter((repo) => !known.has(repo.toLowerCase()) && !connected(repo)).map((repo): FoundRepo => ({ repo, holders: [] }));
  const shown = found.filter((each) => !connected(each.repo));
  return [...shown.map((each) => ({ each, added: false })), ...own.map((each) => ({ each, added: true }))].map(({ each, added }) => ({ ...each, ...(picks.get(each.repo) ?? UNPICKED), added }));
}

/** What a pasted line names: a repository, or why not, in words. */
export type LinkRead = { repo: string } | { why: string };

const REPO_URL = /^(?:https?:\/\/)?(?:www\.)?github\.com\/([A-Za-z0-9_.-]+)\/([A-Za-z0-9_.-]+?)(?:\.git)?(?:[/?#].*)?$/i;
const BOARD_URL = /^(?:https?:\/\/)?(?:www\.)?github\.com\/(?:orgs|users)\/[^/]+\/projects\//i;

/**
 * The repository a pasted line names (board 3.4's "a repository, issue or board link"): an issue link or reference
 * (`issueRefOf`, the engine's `issue_ref`), a repository's page (with `.git`, a path, a query) or `owner/name`. A board
 * link names no repository: it says so.
 */
export function repoOfLink(text: string): LinkRead {
  const line = text.trim();
  const issue = issueRefOf(line);
  if (issue !== null) {
    return { repo: issue.repo };
  }
  if (BOARD_URL.test(line)) {
    return { why: "A board link names no repository. Paste a repository or issue link." };
  }
  const page = REPO_URL.exec(line);
  const repo = page === null ? line : `${page[1]}/${page[2]}`;
  return isRepoName(repo) ? { repo } : { why: `Not a repository or issue link: ${line}` };
}
