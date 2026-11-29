import { useEffect, useState } from "react";
import { attachmentView, formatSize, thumbnailOf } from "../model/attachments";
import type { AssetId } from "../protocol/generated/AssetId";
import type { Attachment } from "../protocol/generated/Attachment";
import { ImageViewer } from "./ui/ImageViewer";
import { TextLink } from "./ui/TextLink";

/** What a file's row says after its name. */
const AFTER_NAME = "font-mono text-fg-muted";

export type AttachmentsProps = {
  items: readonly Attachment[];
  /** Reads an asset's bytes (`HudRuntime.assets.get`); the blob comes untyped. */
  getAsset(id: AssetId): Promise<Blob>;
};

/** What became of an attachment's bytes: a blob URL, or none because they could not be read. */
type Source = { url: string } | { url: null };

/** The id and blob type of each attachment, as JSON: what the blob URLs depend on, by value. */
function sourcesKey(items: readonly Attachment[]): string {
  return JSON.stringify(items.map(({ id, contentType }) => [id, attachmentView(contentType).blobType]));
}

/**
 * A blob URL per attachment id, made once the bytes arrive and revoked when the attachments
 * change or the list unmounts. The blob is typed by `attachmentView`: a picture by its image
 * type (the shell's `asset_get` sends bare bytes), anything else as a download. An asset that
 * cannot be read is marked so, and logged.
 */
function useBlobSources(items: readonly Attachment[], getAsset: (id: AssetId) => Promise<Blob>): ReadonlyMap<string, Source> {
  const [sources, setSources] = useState<ReadonlyMap<string, Source>>(() => new Map());
  const key = sourcesKey(items);
  useEffect(() => {
    let isLive = true;
    const made: string[] = [];
    const settle = (id: AssetId, source: Source) => setSources((current) => new Map(current).set(id, source));
    for (const [id, blobType] of JSON.parse(key) as [AssetId, string][]) {
      getAsset(id).then(
        (blob) => {
          if (isLive) {
            const url = URL.createObjectURL(new Blob([blob], { type: blobType }));
            made.push(url);
            settle(id, { url });
          }
        },
        (error: unknown) => {
          if (isLive) {
            console.error(`attachment ${id} is unavailable:`, error);
            settle(id, { url: null });
          }
        },
      );
    }
    return () => {
      isLive = false;
      for (const url of made) {
        URL.revokeObjectURL(url);
      }
      setSources(new Map());
    };
  }, [key, getAsset]);
  return sources;
}

/**
 * The files an answer or a request carries: a raster image as a
 * 72px thumbnail that opens the image viewer (its Save the download), an SVG as the thumbnail alone
 * (an SVG opened on its own could run script), any other file as a link with its size
 * (`thumbnailOf`). The bytes come from the asset store as blob URLs, read once: the viewer shows
 * the thumbnail's URL, and a thumbnail opens nothing until its bytes arrived. A link saves the file, since the window opens no tabs. A file whose bytes cannot be
 * read says so.
 */
export function Attachments({ items, getAsset }: AttachmentsProps) {
  const sources = useBlobSources(items, getAsset);
  if (items.length === 0) {
    return null;
  }
  return (
    <ul className="m-0 flex list-none flex-wrap gap-2 p-0" aria-label="Attachments">
      {items.map(({ id, name, contentType, sizeBytes }) => {
        const source = sources.get(id);
        const url = source?.url ?? undefined;
        // Ready once its bytes arrived.
        const thumbnail = thumbnailOf(contentType, url !== undefined);
        return (
          <li key={id} className="text-sm/[inherit]">
            {source?.url === null ? (
              <>
                {name} <span className={AFTER_NAME}>unavailable</span>
              </>
            ) : thumbnail === "viewer" && url !== undefined ? (
              // (`viewer` implies the URL; its check only narrows the type.)
              <ImageViewer src={url} name={name} size="tile" />
            ) : thumbnail === "still" ? (
              <ImageViewer.Still src={url} name={name} size="tile" />
            ) : (
              <>
                <TextLink.Download href={url} name={name}>
                  {name}
                </TextLink.Download>{" "}
                <span className={AFTER_NAME}>{formatSize(sizeBytes)}</span>
              </>
            )}
          </li>
        );
      })}
    </ul>
  );
}
