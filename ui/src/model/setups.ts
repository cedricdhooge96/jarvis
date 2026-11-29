/**
 * The connected repositories as the snapshot carries them (`repos`, and `hud.repos`' entries, user-flow
 * P1): where each one's Setup stands, the header line's names and their tones, and the clones of repositories not
 * connected yet, which Settings' "+ Connect a repository" lists. ("Plan first"'s plan rule moved into the flows in
 * user-flow P4: `planFirst.ts`.) A repository with no entry is not connected yet: its Setup is the defaults.
 * Pure: no DOM, no I/O.
 */
import type { HostView } from "../protocol/generated/HostView";
import type { HudState } from "../protocol/generated/HudState";
import type { RepoEntry } from "../protocol/generated/RepoEntry";
import type { RepoView } from "../protocol/generated/RepoView";
import { ASK_WORDS } from "./ask";
import type { Tone } from "./types";

/** The snapshot's connected repositories. */
export type Repos = readonly RepoView[];

/** The entry of `repo` (`owner/name`, in any case), or null for a repository not connected yet. */
export function repoView(repos: Repos, repo: string): RepoView | null {
  const wanted = repo.toLowerCase();
  return repos.find((view) => view.repo.toLowerCase() === wanted) ?? null;
}

/**
 * Who acts on a Setup that is not confirmed (board 0.1: colour says who acts), the tone the header line names its
 * repository in: `attention` (gold) only where the user must answer the setup card, a proposal or a read that failed
 * (the card asks on the defaults); `progress` while Jarvis reads it; `idle` before it reads. None once confirmed, or
 * for a repository not connected.
 */
export type SetupTone = Extract<Tone, "attention" | "progress" | "idle">;

/** A connected repository's entry as `hud.repos` holds it: where its Setup stands, and why its read failed. */
type Entry = Pick<RepoEntry, "state" | "failed">;

/** The tone of `entry`'s Setup ({@link SetupTone}). */
export function setupTone(entry: Entry | null | undefined): SetupTone | null {
  switch (entry?.state) {
    case "proposed":
      return "attention";
    case "unset":
      return entry.failed === undefined ? "idle" : "attention";
    case "reading":
      return "progress";
    case "confirmed":
    case undefined:
      return null;
  }
}

/**
 * One entry of the header's line of repositories: a repository's name (or how many), in the tone of who acts on its
 * Setup, if anyone, and the word beside it where that is the user (D4, board 0.1: never colour alone): the setup
 * card's own word, `SETUP?`.
 */
export type LineRepo = { repo: string; tone: SetupTone | null; chip: typeof ASK_WORDS.setup | null };

/** The line's entry for `repo` in `tone`: the gold tone (the user acts) wears the word. */
function lineRepo(repo: string, tone: SetupTone | null): LineRepo {
  return { repo, tone, chip: tone === "attention" ? ASK_WORDS.setup : null };
}

/** The most repositories the header's line names one by one (board 5.1 draws three); past it, it counts them. */
export const LINE_REPOS = 3;

/**
 * The header's line of repositories (`names`, the connected ones; `entries`: `hud.repos`): up to {@link LINE_REPOS},
 * each by name in its Setup's tone; more, one entry "<n> repositories", gold while a Setup waits for the user; each
 * gold one with its `SETUP?` chip. Names only (Decision D9 U5 A, boards 5.1 and P1-A): the setup card and the
 * HELD · SETUP cells say what a Setup waits for.
 */
export function lineRepos(names: readonly string[], entries: HudState["repos"]): LineRepo[] {
  const named = names.map((repo) => lineRepo(repo, setupTone(entryOf(entries, repo))));
  if (named.length <= LINE_REPOS) {
    return named;
  }
  const waits = named.some(({ tone }) => tone === "attention");
  return [lineRepo(`${named.length} repositories`, waits ? "attention" : null)];
}

/** The entry of `repo` in `entries`, its name in any case. */
function entryOf(entries: HudState["repos"], repo: string): Entry | undefined {
  const wanted = repo.toLowerCase();
  return Object.entries(entries ?? {}).find(([name]) => name.toLowerCase() === wanted)?.[1];
}

/**
 * A clone a host found of a repository that is not connected: what "+ Connect a repository" lists (Decision D2), and
 * where, in words: "On this machine" for the local host, else "On <host>".
 */
export type FoundClone = { repo: string; host: string; path: string; where: string };

/**
 * The clones the hosts' last scans found of repositories not connected yet (`repos`), one per repository: the first
 * host's in the user's order, sorted by repository.
 */
export function unconnectedClones(hosts: readonly Pick<HostView, "name" | "kind" | "clones">[], repos: Repos): FoundClone[] {
  const found = new Map<string, FoundClone>();
  for (const host of hosts) {
    for (const clone of host.clones) {
      const key = clone.repo.toLowerCase();
      if (repoView(repos, clone.repo) === null && !found.has(key)) {
        found.set(key, { repo: clone.repo, host: host.name, path: clone.path, where: host.kind.type === "local" ? "On this machine" : `On ${host.name}` });
      }
    }
  }
  return [...found.values()].toSorted((left, right) => left.repo.localeCompare(right.repo));
}
