import type { AssetMeta } from "../protocol/generated/AssetMeta";
import type { Attachment } from "../protocol/generated/Attachment";
import type { IssueList } from "../protocol/generated/IssueList";
import type { IssueRow } from "../protocol/generated/IssueRow";
import type { RelayFrame } from "../protocol/generated/RelayFrame";
import type { Reply } from "../protocol/generated/Reply";
import type { Request } from "../protocol/generated/Request";
import type { ReviewRequestRow } from "../protocol/generated/ReviewRequestRow";
import type { SourcePreview } from "../protocol/generated/SourcePreview";

/**
 * The HUD's seam to the engine. `send` resolves with the request's reply for every engine
 * outcome, a refusal (`ok: false`) included, and rejects only when the transport itself
 * fails. `subscribe` delivers every relayed frame in channel order, replies included; a new
 * subscriber gets the current engine status, then the current snapshot.
 */
export interface Transport {
  send(request: Request): Promise<Reply>;
  putAsset(meta: AssetMeta, bytes: Uint8Array, req: string): Promise<Reply>;
  getAsset(id: string): Promise<Blob>;
  subscribe(onFrame: (frame: RelayFrame) => void): () => void;
}

/** The reply inside a reply frame, without the frame's tags. */
export function replyOf({ req, ok, rev, result, error }: Reply): Reply {
  return { req, ok, rev, ...(result === undefined ? {} : { result }), ...(error === undefined ? {} : { error }) };
}

/**
 * The asset record an `asset.put` reply's `result` carries (`AssetRecord`, camelCase), checked
 * at the boundary: the generated `Reply` types it `unknown`.
 */
export function assetRecordOf(result: unknown): Attachment {
  if (typeof result === "object" && result !== null) {
    const { id, name, contentType, sizeBytes } = result as Record<string, unknown>;
    if (typeof id === "string" && typeof name === "string" && typeof contentType === "string" && typeof sizeBytes === "number") {
      return { id, name, contentType, sizeBytes };
    }
  }
  throw new Error("the engine's asset record is malformed");
}

/**
 * The issue list an `issues.list` reply's `result` carries (`IssueList`, D13), checked at the boundary: the generated
 * `Reply` types it `unknown`. A row that is not an issue is left out.
 */
export function issueListOf(result: unknown): IssueList {
  if (typeof result === "object" && result !== null) {
    const { issues, more } = result as Record<string, unknown>;
    if (Array.isArray(issues) && typeof more === "boolean") {
      return { issues: issues.filter(isIssueRow).map(({ ref, title, labels, assignee }) => ({ ref, title, labels: [...labels], assignee })), more };
    }
  }
  throw new Error("the engine's issue list is malformed");
}

function isIssueRow(row: unknown): row is IssueRow {
  if (typeof row !== "object" || row === null) {
    return false;
  }
  const { ref, title, labels, assignee } = row as Record<string, unknown>;
  return (
    typeof ref === "string" &&
    typeof title === "string" &&
    Array.isArray(labels) &&
    labels.every((label) => typeof label === "string") &&
    (assignee === null || typeof assignee === "string")
  );
}

/**
 * What Jarvis understood of a source, as a `source.preview` reply's `result` carries it (`SourcePreview`, D13), checked
 * at the boundary: the generated `Reply` types it `unknown`.
 */
export function sourcePreviewOf(result: unknown): SourcePreview {
  if (typeof result === "object" && result !== null) {
    const { understood, count, repo, error, repos, drafts, rows } = result as Record<string, unknown>;
    if (
      typeof understood === "string" &&
      (count === null || typeof count === "number") &&
      (repo === null || typeof repo === "string") &&
      (error === null || typeof error === "string") &&
      (repos === undefined || typeof repos === "number") &&
      (drafts === undefined || typeof drafts === "number") &&
      (rows === undefined || (Array.isArray(rows) && rows.every(isReviewRequestRow)))
    ) {
      return {
        understood,
        count,
        repo,
        error,
        ...(repos === undefined ? {} : { repos }),
        ...(drafts === undefined ? {} : { drafts }),
        ...(rows === undefined ? {} : { rows: rows as ReviewRequestRow[] }),
      };
    }
  }
  throw new Error("the engine's source preview is malformed");
}

/** One PR of the Reviews preview (`ReviewRequestRow`). */
function isReviewRequestRow(row: unknown): boolean {
  if (typeof row !== "object" || row === null) {
    return false;
  }
  const { repo, number, title, author } = row as Record<string, unknown>;
  return typeof repo === "string" && typeof number === "number" && typeof title === "string" && typeof author === "string";
}
