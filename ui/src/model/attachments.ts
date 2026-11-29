/**
 * The files a request, an answer or a message carries: which are accepted, how big, what the inbox stores of them,
 * and the upload through the asset port: `uploadAttachments`, over the app's asset commands (`Transport.putAsset`,
 * `asset.delete`). Pure but for the port and `crypto`.
 */
import type { AssetId } from "../protocol/generated/AssetId";
import type { AssetMeta } from "../protocol/generated/AssetMeta";
import type { Attachment } from "../protocol/generated/Attachment";
import { awaitsAnswer, type StoredQuestion } from "./types";

const MIB = 1024 * 1024;
/** The largest file the engine stores: 20 MiB. */
export const MAX_BYTES = 20 * MIB;
const MAX_SVG_BYTES = 2 * MIB;
const TYPES_BY_EXTENSION: Readonly<Record<string, string>> = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  gif: "image/gif",
  webp: "image/webp",
  svg: "image/svg+xml",
  pdf: "application/pdf",
  txt: "text/plain",
  md: "text/markdown",
  csv: "text/csv",
  json: "application/json",
};
const ACCEPTED_TYPES: ReadonlySet<string> = new Set(Object.values(TYPES_BY_EXTENSION));

/** The file picker's `accept`: the accepted extensions. */
export const ACCEPT = Object.keys(TYPES_BY_EXTENSION)
  .map((extension) => `.${extension}`)
  .join(",");

/** The image types a stored attachment shows as a picture (besides an SVG): the accepted ones. */
const PICTURE_TYPES: ReadonlySet<string> = new Set(["image/png", "image/jpeg", "image/gif", "image/webp"]);

/** How a stored attachment shows, and the type its blob gets. */
export type AttachmentView = { kind: "image" | "svg"; blobType: string } | { kind: "file"; blobType: "application/octet-stream" };

/**
 * How a stored attachment shows: an accepted image as a picture and an
 * SVG as a picture without a link (an SVG opened on its own could run script), typed by its media
 * type without parameters, in lower case. Anything else is a download: its blob is
 * `application/octet-stream`, so a stored type such as `text/html` is never rendered as a page.
 */
export function attachmentView(contentType: string): AttachmentView {
  const mediaType = (contentType.split(";")[0] ?? "").trim().toLowerCase();
  if (mediaType === "image/svg+xml") {
    return { kind: "svg", blobType: mediaType };
  }
  return PICTURE_TYPES.has(mediaType) ? { kind: "image", blobType: mediaType } : { kind: "file", blobType: "application/octet-stream" };
}

/**
 * How a file's picture shows, picked or sent: `viewer`, a raster image whose thumbnail opens the
 * image viewer; `still`, an SVG's thumbnail alone (an `<img>` runs no script, but an SVG is never
 * shown on its own, where it could); `none`, a file with no picture, a chip or a link.
 */
export type Picture = "viewer" | "still" | "none";

/** The one rule of which files open in the image viewer: the raster types only. */
export function pictureOf(contentType: string): Picture {
  switch (attachmentView(contentType).kind) {
    case "image":
      return "viewer";
    case "svg":
      return "still";
    case "file":
      return "none";
  }
}

/**
 * What a file's thumbnail does now: `viewer` opens the image viewer, only for a raster image that
 * is `ready` (its bytes there, not uploading: a viewer opened before could be taken away under the
 * user by a read that fails or a send that clears the file); `still` is a picture that opens
 * nothing (an SVG, or a raster image not ready); `none`, no picture.
 */
export function thumbnailOf(contentType: string, ready: boolean): Picture {
  const picture = pictureOf(contentType);
  return picture === "viewer" && !ready ? "still" : picture;
}

/** A Question card's scope of picked files: `question:<id>` (`ChoiceCard`, `QaCard`). */
const QUESTION_SCOPE = "question:";

/**
 * The scopes of picked files to let go: a Question's (`question:<id>`) once its Question no longer
 * awaits an answer (answered or dismissed elsewhere, or gone from the state), as nothing will send
 * them. The add dialog's and a message's scopes are never let go here.
 */
export function scopesToLetGo(scopes: Iterable<string>, questions: readonly Pick<StoredQuestion, "id" | "status">[]): string[] {
  const awaiting = new Set(questions.filter(awaitsAnswer).map(({ id }) => `${QUESTION_SCOPE}${id}`));
  return [...scopes].filter((scope) => scope.startsWith(QUESTION_SCOPE) && !awaiting.has(scope));
}

/** The most files one request or answer carries. */
export const MAX_ATTACHMENTS = 8;

/** What the check reads of a file. */
export type FileFacts = Pick<File, "name" | "size" | "type">;

/** The seam to the asset store: `Transport.putAsset` and `asset.delete` behind two calls. */
export type AssetPort = {
  put(meta: AssetMeta, bytes: Uint8Array): Promise<Attachment>;
  remove(id: AssetId): Promise<void>;
};

/** The HUD's one path to the asset store (`HudRuntime.assets`): the port, and an asset read back as bare bytes. */
export type Assets = AssetPort & { get(id: AssetId): Promise<Blob> };

/** A picked file, keyed so its row can show its own progress. */
export type PendingFile = { key: string; file: File };

function typeOf(file: FileFacts): string | null {
  const extension = /\.([a-z0-9]+)$/i.exec(file.name)?.[1]?.toLowerCase();
  if (extension) {
    return TYPES_BY_EXTENSION[extension] ?? null;
  }
  return ACCEPTED_TYPES.has(file.type) ? file.type : null;
}

/** The upload type of `file` as {type}, or {error} naming why the file is refused, given `pendingCount` files already picked. */
export function attachmentCheck(file: FileFacts, pendingCount: number): { type: string } | { error: string } {
  if (pendingCount >= MAX_ATTACHMENTS) {
    return { error: `${file.name}: at most ${MAX_ATTACHMENTS} files` };
  }
  const type = typeOf(file);
  if (type === null) {
    return { error: `${file.name}: this type is not accepted` };
  }
  if (file.size === 0) {
    return { error: `${file.name} is empty` };
  }
  const limit = type === "image/svg+xml" ? MAX_SVG_BYTES : MAX_BYTES;
  if (file.size > limit) {
    return { error: `${file.name} is larger than ${limit / MIB} MiB` };
  }
  return { type };
}

/** What `pasteAsksTheShell` reads of a paste's `clipboardData`. */
export type PastedData = { types: readonly string[]; files: { length: number } };

/**
 * Whether a paste asks the shell for the clipboard's picture: WebKitGTK hands the page a paste with
 * no type and no file when the clipboard holds a picture, so a paste that carries nothing at all
 * asks, when there is a shell to ask (none in a remote tab). A text paste or a file paste never
 * asks: its text goes into the field at once, its file is taken from the event.
 */
export function pasteAsksTheShell(pasted: PastedData | null, hasShell: boolean): boolean {
  return hasShell && (pasted === null || (pasted.types.length === 0 && pasted.files.length === 0));
}

/** A byte count as "900 B", "12 KB" or "1.5 MB". */
export function formatSize(bytes: number): string {
  if (bytes < 1000) {
    return `${bytes} B`;
  }
  if (bytes < MIB) {
    return `${Math.round(bytes / 1000)} KB`;
  }
  return `${(bytes / MIB).toFixed(1)} MB`;
}

/**
 * A file name as the inbox stores it: letters, digits, spaces, dots, dashes and underscores, the rest `_`, at most
 * 100 characters. Jarvis puts it in a prompt and a path; the user's file name is not trusted to be harmless there.
 */
export function safeName(name: string | null | undefined): string {
  const cleaned = String(name ?? "").replace(/[^\w. -]+/g, "_").replace(/^[.\s]+/, "").slice(0, 100);
  return cleaned || "file";
}

/**
 * A new asset id: 16 random bytes as 32 lowercase hex characters, so it is never a Windows device name (`CON`, `NUL`,
 * `COM1`, …) or an unsafe file name. `random` fills the bytes (`crypto.getRandomValues`, called on `crypto`: unbound
 * it throws).
 */
export function newAssetId(
  random: (bytes: Uint8Array<ArrayBuffer>) => Uint8Array = (bytes) => crypto.getRandomValues(bytes),
): AssetId {
  return Array.from(random(new Uint8Array(16)), (byte) => byte.toString(16).padStart(2, "0")).join("");
}

function reasonOf(error: unknown): string {
  if (typeof error === "object" && error !== null) {
    const { message, code } = error as { message?: unknown; code?: unknown };
    if (typeof message === "string") {
      return message;
    }
    if (typeof code === "string") {
      return code;
    }
  }
  return "unknown error";
}

/**
 * Uploads the picked files in order and resolves the records a doc stores (the stored name is `safeName`), calling
 * `onUploaded(index)` after each file. A file of a type it does not accept refuses the lot before anything uploads;
 * an upload that fails removes the files already uploaded and rejects with the reason. The asset keeps the name the
 * user chose; the type is the one `attachmentCheck` accepted.
 */
export async function uploadAttachments(
  port: AssetPort,
  pending: readonly PendingFile[],
  onUploaded: (index: number) => void = () => undefined,
): Promise<Attachment[]> {
  const typed = pending.map(({ file }) => {
    const contentType = typeOf(file);
    if (contentType === null) {
      throw new Error(`${file.name}: this type is not accepted`);
    }
    return { file, contentType };
  });
  const records: Attachment[] = [];
  for (const [index, { file, contentType }] of typed.entries()) {
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      const stored = await port.put({ id: newAssetId(), name: file.name, contentType }, bytes);
      records.push({ id: stored.id, name: safeName(file.name), contentType: stored.contentType, sizeBytes: stored.sizeBytes });
      onUploaded(index);
    } catch (error) {
      for (const { id } of records) {
        await port.remove(id).catch(() => undefined);
      }
      throw new Error(reasonOf(error), { cause: error });
    }
  }
  return records;
}
