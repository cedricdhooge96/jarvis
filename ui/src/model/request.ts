/* A request from the add dialog: its kind, its cell and what the hive shows. */
import type { InboxId } from "../protocol/generated/InboxId";
import type { Link } from "../protocol/generated/Link";
import type { RequestType } from "../protocol/generated/RequestType";
import type { StoredRequest } from "./types";
import { GITHUB_REPO } from "./items";
import { issueRefOf } from "./addWork";
import { clockTime } from "./time";

const ISSUE_NUMBER = /^#?\d+$/;

/** The repository a request's text names by its issue link or reference (`issueRefOf`, Add work's one parse); null otherwise. */
export function namedRepo(text: string): string | null {
  return issueRefOf(text)?.repo ?? null;
}

/** "issue" for a GitHub issue URL, an "owner/repo#n" reference or an issue number ("#130", "130"), else "text". */
export function requestKind(text: string): RequestType {
  const trimmed = text.trim();
  return namedRepo(trimmed) !== null || ISSUE_NUMBER.test(trimmed) ? "issue" : "text";
}

/** The requests the hive shows: pending, rejected and noted ones, oldest first. */
export function shownRequests<R extends Pick<StoredRequest, "status" | "createdAt">>(requests: readonly R[]): R[] {
  return requests
    .filter((candidate) => candidate.status === "pending" || candidate.status === "rejected" || candidate.status === "noted")
    .toSorted((left, right) => Date.parse(left.createdAt) - Date.parse(right.createdAt));
}

/** The link of a request's repository, when it names a GitHub `owner/name`; null otherwise. */
export function requestRepoLink(request: Pick<StoredRequest, "repo">): Link | null {
  const repo = request.repo ?? "";
  return GITHUB_REPO.test(repo) ? { label: repo, url: `https://github.com/${repo}` } : null;
}

/**
 * Whether the user may delete a request doc (Withdraw or Dismiss): once Jarvis rejected it, or while Jarvis has not
 * taken it. The engine's `InboxDoc::may_withdraw` decides (the fake engine's copy is `engineMayWithdraw` in
 * `transport/fixture.ts`); this says whether to offer it.
 */
export function mayWithdraw(request: Pick<StoredRequest, "status" | "doneAt">): boolean {
  return request.status === "rejected" || request.status === "noted" || (request.status === "pending" && !request.doneAt);
}

/** The hive cell id of a request, the selection's key for it. */
export function requestCellId(id: InboxId): string {
  return `request-${id}`;
}

/** The hive cell of a pending or rejected request. */
export function requestCell(request: Pick<StoredRequest, "id" | "status"> & Partial<StoredRequest>) {
  const isRejected = request.status === "rejected";
  const isNoted = request.status === "noted";
  return {
    id: requestCellId(request.id),
    requestId: request.id,
    label: isRejected ? "REJECTED" : isNoted ? "NOTED" : "ADD · pending",
    phoneLabel: isRejected ? "REJECTED" : isNoted ? "NOTED" : "PENDING",
    line2: `Requested ${clockTime(request.createdAt)}`,
    tone: isRejected ? ("blocked" as const) : ("idle" as const),
    rejected: isRejected,
  };
}
