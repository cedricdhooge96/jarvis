/* An Item's name, id, links and counts. */
import type { Item } from "../protocol/generated/Item";
import type { ItemId } from "../protocol/generated/ItemId";
import type { Link } from "../protocol/generated/Link";
import type { StoredItem, HistoryEntry } from "./types";
import { cellGroup, type CellGroup, type CellWord } from "./cell";
import { jarvisActs } from "./step";

/** The short name of an item: the last segment of its repository and its issue number, as "demo-101". */
export function repoAndNumber(item: Pick<Item, "repo" | "n">): string {
  return `${item.repo.split("/").at(-1)}-${item.n}`;
}

/** The id of an item: its key in the state doc, else its repository and number as "acme-demo-101". */
export function itemId(item: Pick<Item, "repo" | "n"> & { id?: ItemId }): ItemId {
  return item.id ?? `${item.repo.replaceAll("/", "-")}-${item.n}`;
}

export const GITHUB_REPO = /^[\w.-]+\/[\w.-]+$/;

/** A PR's page on GitHub: `repo`'s pull request `number`. */
export function prUrl(repo: string, number: number): string {
  return `https://github.com/${repo}/pull/${number}`;
}

/** An issue's page on GitHub: `repo`'s issue `number`. */
export function issueUrl(repo: string, number: number): string {
  return `https://github.com/${repo}/issues/${number}`;
}

const ISSUE_NUMBER_TEXT = /^\d+$/;

/**
 * A review item's `n` is its PR's number, never an issue's: it links its PR from `n` before a read stored one, and an
 * issue only when a take over made one (`takenOver.issue`).
 */
function reviewLinks(item: Pick<Item, "repo" | "n" | "pr">, requested: NonNullable<Item["requestedReview"]>): Link[] {
  if (!GITHUB_REPO.test(item.repo)) {
    return [];
  }
  const issue = requested.takenOver?.issue;
  const pr = item.pr?.number ?? Number(item.n);
  return [...(issue === undefined ? [] : [{ label: `Issue #${issue}`, url: issueUrl(item.repo, issue) }]), { label: `PR #${pr}`, url: prUrl(item.repo, pr) }];
}

function derivedLinks(item: Pick<Item, "repo" | "n" | "url" | "pr"> & Partial<Pick<Item, "requestedReview">>): Link[] {
  if (item.requestedReview !== undefined) {
    return reviewLinks(item, item.requestedReview);
  }
  const isGitHub = GITHUB_REPO.test(item.repo);
  const hasIssueNumber = ISSUE_NUMBER_TEXT.test(String(item.n));
  const issue = item.url ?? (isGitHub && hasIssueNumber ? issueUrl(item.repo, Number(item.n)) : null);
  const links: Link[] = issue ? [{ label: `Issue #${item.n}`, url: issue }] : [];
  if (isGitHub && item.pr?.number) {
    links.push({ label: `PR #${item.pr.number}`, url: prUrl(item.repo, item.pr.number) });
  }
  return links;
}

/**
 * The links an item shows: its issue (`url`, or the GitHub issue of `repo` and a numeric `n`) and its PR, then
 * its own `links`, each url once. A request-born item ("req-1") has no issue link, nor has a review item from its number.
 */
export function itemLinks(item: Pick<Item, "repo" | "n" | "url" | "pr" | "links"> & Partial<Pick<Item, "requestedReview">>): Link[] {
  const stored: Link[] = Array.isArray(item.links) ? item.links : [];
  const seen = new Set<string | undefined>();
  return [...derivedLinks(item), ...stored].filter((link) => {
    if (seen.has(link?.url)) {
      return false;
    }
    seen.add(link?.url);
    return true;
  });
}

/** The engine's line when a cherry-pick starts (`pr_merge::cherry_pick_line`): the merged PR and the branch. */
export const CHERRY_PICK_LINE = /^cherry-pick of PR #(\d+) onto (\S+)$/;

/**
 * The panel's line of a `cherry-pick` Item (3A-U1): "cherry-pick PR #<q> onto <branch>" once its PR is open,
 * else the engine's own line "cherry-pick of PR #<p> onto <branch>"; null for any other Item or with no such line.
 * The branch is engine-only on the Item, so the newest such history line names it.
 */
export function cherryPickLine(item: Pick<StoredItem, "class" | "pr" | "history">): string | null {
  if (item.class !== "cherry-pick") {
    return null;
  }
  const newest = item.history
    .filter((entry) => CHERRY_PICK_LINE.test(entry.line))
    .reduce<HistoryEntry | null>((found, entry) => (!found || entry.at > found.at ? entry : found), null);
  const branch = newest ? CHERRY_PICK_LINE.exec(newest.line)?.[2] : undefined;
  if (!newest || !branch) {
    return null;
  }
  return item.pr ? `cherry-pick PR #${item.pr.number} onto ${branch}` : newest.line;
}

/** The ring counts of the items. */
export type Counts = { todo: number; working: number; inReview: number; merged: number; blocked: number };

const COUNT_KEYS: Partial<Record<string, keyof Counts>> = {
  done: "merged",
  "in-review": "inReview",
  "cherry-pick": "inReview",
  todo: "todo",
  resume: "todo",
  chained: "todo",
  umbrella: "todo",
  blocked: "blocked",
};

export function emptyCounts(): Counts {
  return { todo: 0, working: 0, inReview: 0, merged: 0, blocked: 0 };
}

function countKeyOf(item: Pick<Item, "class" | "worker" | "step" | "next" | "pr">): keyof Counts | null {
  const workerState = item.worker?.state;
  // While Jarvis runs the checks, publishes or answers, the engine keeps the Worker blocked: it is work, not a problem
  // (`jarvisActs`, Ruling R47).
  if (workerState === "working" || jarvisActs(item) !== null) {
    return "working";
  }
  if (workerState === "blocked" || workerState === "failed") {
    return "blocked";
  }
  return COUNT_KEYS[item.class] ?? null;
}

/** The ring counts of the items; a skipped or unknown item counts nowhere. */
export function countsOf(items: readonly Pick<Item, "class" | "worker" | "step" | "next" | "pr">[]): Counts {
  const counts = emptyCounts();
  for (const item of items) {
    const key = countKeyOf(item);
    if (key) {
      counts[key] += 1;
    }
  }
  return counts;
}

/** How many cells each group holds (board 0.2's reactor arcs by group). */
export type GroupCounts = Record<Exclude<CellGroup, "none">, number>;

/** How many of `words` each group holds; a skipped or unknown cell counts nowhere. */
export function groupCounts(words: readonly CellWord[]): GroupCounts {
  const counts: GroupCounts = { "needs-you": 0, working: 0, waits: 0, problem: 0, done: 0 };
  for (const word of words) {
    const group = cellGroup(word);
    if (group !== "none") {
      counts[group] += 1;
    }
  }
  return counts;
}
