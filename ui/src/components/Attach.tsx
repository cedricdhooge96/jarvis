import type { Attach as AttachState } from "../hooks/useAttach";
import { formatSize, thumbnailOf } from "../model/attachments";
import { FileChip } from "./ui/FileChip";
import { FilePicker } from "./ui/FilePicker";
import { ImageViewer } from "./ui/ImageViewer";
import { LineIcon } from "./ui/LineIcon";
import { Pane } from "./ui/Pane";

/** The id of the page's one help text, which every card's paperclip is described by. */
export const ATTACH_HELP_ID = "attach-help";

const HELP = "Images, PDF, text, Markdown, CSV or JSON; up to 20 MiB each (SVG 2 MiB), 8 files at most.";

export type AttachClipProps = {
  attach: AttachState;
  /** The help text it is described by: the page's (`ATTACH_HELP_ID`), or the dialog's own. */
  helpId?: string;
  disabled?: boolean;
  /** `attach-<question>` on a card. */
  id?: string;
  /** `add-attach` in the add dialog. */
  "data-part"?: string;
  /** The hook on its file input: `file-input`, or `file-input-add` in the add dialog. */
  inputPart: string;
};

/**
 * The paperclip with its gold count: it opens the
 * scope's file picker. It goes inside the field before Send, at a request's bottom right, or
 * before Send results on a QA card.
 */
function Clip({ attach, helpId = ATTACH_HELP_ID, disabled = false, id, "data-part": dataPart, inputPart }: AttachClipProps) {
  const count = attach.pending.length;
  return (
    <FilePicker {...attach.pickerProps} data-part={inputPart}>
      <FilePicker.Trigger
        id={id}
        data-part={dataPart}
        data-action="pick-files"
        data-scope={attach.scope}
        aria-label={count > 0 ? `Attach files, ${count} chosen` : "Attach files"}
        aria-describedby={helpId}
        disabled={disabled}
      >
        <LineIcon size={20}>
          <path d="M21 11.5l-8.6 8.6a5.5 5.5 0 01-7.8-7.8l9.2-9.2a3.7 3.7 0 015.2 5.2l-9.2 9.2a1.8 1.8 0 01-2.6-2.6l8.5-8.5" />
        </LineIcon>
        {count > 0 ? (
          <span className="text-attention" aria-hidden="true">
            {count}
          </span>
        ) : null}
      </FilePicker.Trigger>
    </FilePicker>
  );
}

/**
 * The chosen files as chips under the field (`chipsMarkup`), each with a named Remove; while
 * they upload each says sent or uploading and has no Remove. A picture shows its thumbnail in place
 * of the icon (`thumbnailOf`, ready unless the files upload): a raster image's opens the viewer,
 * an SVG's opens nothing. Nothing while none is chosen.
 */
function Chips({ attach }: { attach: AttachState }) {
  if (attach.pending.length === 0) {
    return null;
  }
  return (
    <FileChip.List aria-label="Files to send">
      {attach.pending.map(({ key, name, type, size, preview }) => {
        const isSent = attach.sent.has(key);
        const thumbnail = thumbnailOf(type, !attach.isUploading);
        return (
          <FileChip
            key={key}
            name={name}
            kind={thumbnail === "none" ? "file" : "image"}
            status={attach.isUploading ? (isSent ? "sent" : "uploading") : formatSize(size)}
            uploading={attach.isUploading && !isSent}
            thumbnail={
              preview === null ? undefined : thumbnail === "viewer" ? (
                <ImageViewer src={preview} name={name} size="chip" />
              ) : (
                <ImageViewer.Still src={preview} name={name} size="chip" />
              )
            }
          >
            {attach.isUploading ? null : (
              <FileChip.Remove name={name} data-action="remove-file" data-scope={attach.scope} data-key={key} onClick={() => attach.remove(key)} />
            )}
          </FileChip>
        );
      })}
    </FileChip.List>
  );
}

/** Why the last pick or upload of a card failed (`.attach-error`); the add dialog shows it in its own error line. */
function AttachError({ attach }: { attach: AttachState }) {
  return attach.error ? (
    <Pane.Note tone="danger" role="alert">
      {attach.error}
    </Pane.Note>
  ) : null;
}

/** The files a card sends: its chips, then why the last pick or upload failed. */
function Files({ attach }: { attach: AttachState }) {
  return (
    <>
      <Chips attach={attach} />
      <AttachError attach={attach} />
    </>
  );
}

/** What the paperclip takes, for a screen reader (`#attach-help`, `#add-attach-help`). */
function Help({ id }: { id: string }) {
  return (
    <span className="sr-only" id={id}>
      {HELP}
    </span>
  );
}

/**
 * A scope's attachments as its parts: they are not one block (the paperclip is
 * inside the field, the chips under the answer row), so the caller places each.
 */
export const Attach = { Clip, Chips, Files, Help };
