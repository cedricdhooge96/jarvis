/*
 * Add work (board 4.1): the issue links the user pasted, as the HUD understood them ("Jarvis understood", each with its
 * flow chip, `flowChoice.ts`), and the choice the dialog remembers ("Start after rating" or "Hold for my Yes"). The HUD reads each line itself, against
 * the connected repositories (`HudState.repos`); the engine reads the issue after the Add.
 */
import type { Flows } from "./planFirst";
import type { StoredItem } from "./types";

/** An issue link or reference: its repository as written, and its number. */
export type IssueRef = { repo: string; number: number };

// The engine's `issue_ref` (`domain/request.rs`): only the host name is read whatever its case.
const ISSUE_URL = /^(?:https?:\/\/)?(?:www\.)?[Gg][Ii][Tt][Hh][Uu][Bb]\.[Cc][Oo][Mm]\/([A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+)\/issues\/([0-9]+)(?:[/?#].*)?$/;

const ISSUE_REFERENCE = /^([A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+)#([0-9]+)$/;

/** The largest issue number the engine reads (a `u32`). */
const MAX_ISSUE_NUMBER = 4_294_967_295;

/** The engine's `RepoName::new`: `owner/name`, each half of `[A-Za-z0-9_.-]`, neither `.` nor `..`. */
export function isRepoName(text: string): boolean {
  const halves = text.split("/");
  return halves.length === 2 && halves.every((half) => /^[A-Za-z0-9_.-]+$/.test(half) && half !== "." && half !== "..");
}

/**
 * The issue a line names, as the engine's `issue_ref` reads it: a GitHub issue URL (`https://github.com/<owner>/<repo>/issues/<n>`,
 * the scheme and `www.` optional, then a `/`, a query or an anchor) or `<owner>/<repo>#<n>`; the repository a `RepoName`,
 * `n` from 1 to a `u32`'s largest. Null otherwise.
 */
export function issueRefOf(text: string): IssueRef | null {
  const trimmed = text.trim();
  const found = ISSUE_REFERENCE.exec(trimmed) ?? ISSUE_URL.exec(trimmed);
  if (!found || !isRepoName(found[1]!)) {
    return null;
  }
  const number = Number(found[2]);
  return number > 0 && number <= MAX_ISSUE_NUMBER ? { repo: found[1]!, number } : null;
}

/**
 * One line of the pasted links, as the HUD understood it:
 * - `issue`: an issue of a connected repository (`repo` is its connected name), with its title when an Item of the
 *   board holds it; `ref` is what the `addWork` doc sends, `<repo>#<n>`.
 * - `connect`: an issue of a repository that is not connected: the row offers to connect it (board 4.1's FAILS).
 * - `unread`: a line that names no issue.
 */
export type UnderstoodRow =
  | { kind: "issue"; ref: string; repo: string; number: number; title: string | null; flow?: string; why: FlowWhy }
  | { kind: "connect"; ref: string; repo: string; number: number }
  | { kind: "unread"; text: string };

/** What the understood rows read beyond the text: the connected repositories, the board's Items and each repository's flows (the flow chip's choices). */
export type UnderstoodFacts = {
  repos: readonly string[];
  items: readonly Pick<StoredItem, "repo" | "n" | "title" | "flow" | "flowProposed">[];
  flows?: Flows;
};

/** Why a row has its flow, in one word (Ruling R48): `label <name>`, `proposed` or `your pick`. */
export type FlowWhy = string;

/**
 * Why an Item has its flow, from the engine's `Item.flowProposed` (Ruling R48): a label rule's `label <name>` as the
 * engine wrote it; `proposed` for the rating's proposal, for an Item with no flow yet, or for no Item; `your pick` for a
 * flow the user picked (it carries no `flowProposed`). The HUD never matches labels to rules itself.
 */
export function flowWhyOf(item: Pick<StoredItem, "flow" | "flowProposed"> | undefined): FlowWhy {
  if (item?.flowProposed !== undefined && item.flowProposed !== null) {
    return item.flowProposed.startsWith("label ") ? item.flowProposed : "proposed";
  }
  return item?.flow === undefined || item.flow === null ? "proposed" : "your pick";
}

/**
 * The pasted text, one row per line that is not blank, in its order; a second line that names the same issue as an
 * earlier one adds no row. A repository matches its connected name whatever its case, as the engine's names do.
 */
export function understoodRows(text: string, { repos, items }: UnderstoodFacts): UnderstoodRow[] {
  const seen = new Set<string>();
  const rows: UnderstoodRow[] = [];
  for (const line of text.split("\n").map((each) => each.trim())) {
    if (line === "") {
      continue;
    }
    const found = issueRefOf(line);
    if (!found) {
      rows.push({ kind: "unread", text: line });
      continue;
    }
    const connected = repos.find((repo) => repo.toLowerCase() === found.repo.toLowerCase());
    const repo = connected ?? found.repo;
    const ref = `${repo}#${found.number}`;
    if (seen.has(ref.toLowerCase())) {
      continue;
    }
    seen.add(ref.toLowerCase());
    if (connected === undefined) {
      rows.push({ kind: "connect", ref, repo, number: found.number });
      continue;
    }
    const item = items.find((each) => each.n === found.number && each.repo.toLowerCase() === repo.toLowerCase());
    // An Item the board holds shows its own flow on the chip (the engine's proposal or an earlier pick).
    rows.push({ kind: "issue", ref, repo, number: found.number, title: item?.title ?? null, ...(item?.flow === undefined || item.flow === null ? {} : { flow: item.flow }), why: flowWhyOf(item) });
  }
  return rows;
}

/** The refs Add sends: the issue rows' only; a repository that is not connected waits for its Connect. */
export function refsToAdd(rows: readonly UnderstoodRow[]): string[] {
  return rows.flatMap((row) => (row.kind === "issue" ? [row.ref] : []));
}

/**
 * The links field once an Add went: each line but those of an issue it sent (`sent`, its refs), in their order, one
 * per line. A repository to connect, a line that names no issue, and whatever the user typed while the Add was on its
 * way stay; a second line of a sent issue goes with it.
 */
export function linesNotSent(text: string, sent: readonly string[], facts: UnderstoodFacts): string {
  const went = new Set(sent.map((ref) => ref.toLowerCase()));
  return text
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => {
      const [row] = understoodRows(line, facts);
      return line !== "" && !(row?.kind === "issue" && went.has(row.ref.toLowerCase()));
    })
    .join("\n");
}

/** "Start after rating" or "Hold for my Yes" (D5): what a new Item does once it is rated. */
export type AfterRating = "start" | "hold";

/** Where the viewer's last choice of the switch is kept across reloads (spec §5.4: "It remembers the last choice"). */
export const AFTER_RATING_KEY = "jarvisHud.afterRating";

/** The stored choice; "start" when none is stored or the value is not one of the two. */
export function afterRatingOf(stored: string | null): AfterRating {
  return stored === "hold" ? "hold" : "start";
}
