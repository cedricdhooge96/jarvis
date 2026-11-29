import type { ComponentProps, ReactNode } from "react";
import { bareIconControl } from "./bareIconControl";
import { chipBox } from "./chipBox";
import { PICTURE_PATHS } from "./ImageViewer";
import { LineIcon } from "./LineIcon";
import { recipe } from "./recipe";
import { useTooltip } from "./Tooltip";

/*
 * The attachment chip: a picked file waiting to be sent, at least
 * 44px tall on every width so its Remove keeps the touch target. The start screen's later `.chip`
 * rule cascades over it: 3px by 8px padding, the line border, mono 12px in
 * the text colour, so a chip with its 42px Remove stands 50px (52px on the phone, its Remove 44px). While it uploads it has no Remove,
 * says so, and an indeterminate bar runs along its bottom edge (`.chip.uploading`). Its own shape
 * (Ruling 6a): neither `OwnerChip` nor `StateChip`; its box is `chipBox`, shared with `MonoChip`.
 */
const list = recipe({ base: "m-0 flex list-none flex-wrap gap-1.5 p-0", variants: {}, defaults: {} });

/** The file's name: its stem, then its extension, which is never cut. */
const name = recipe({ base: "flex min-w-0 items-baseline", variants: {}, defaults: {} });

/**
 * The name's stem: cut with an ellipsis on one line on a desktop (whole in the name's tooltip). On
 * the phone, which has no hover, a picture's stays cut (its viewer's title holds the whole name);
 * another file's shows whole, its lines broken only after a separator (`<wbr>`), never mid-word.
 */
const stem = recipe({
  base: "min-w-0 overflow-hidden text-ellipsis whitespace-nowrap",
  variants: {
    phone: {
      cut: "",
      whole: "max-wide:overflow-visible max-wide:whitespace-normal max-wide:wrap-break-word",
    },
  },
  defaults: { phone: "cut" },
});

/** The extension, kept whole beside its stem. */
const extension = recipe({ base: "flex-none whitespace-nowrap", variants: {}, defaults: {} });

/** The longest extension kept whole beside its stem, in characters after the dot (`.webp`, `.tar.gz`'s `.gz`). */
const MAX_EXTENSION = 8;

/** `name` as its stem and its extension (`.png`); a name with no dot past its first letter, or a longer extension, has none. */
function split(fileName: string): [string, string] {
  const dot = fileName.lastIndexOf(".");
  // An extension is kept whole and cannot shrink: a very long one is part of the stem, which is cut.
  return dot > 0 && fileName.length - dot - 1 <= MAX_EXTENSION ? [fileName.slice(0, dot), fileName.slice(dot)] : [fileName, ""];
}

/** `text` with a line-break chance after each separator (`-`, `_`, `.`, a space). */
function breakable(text: string): ReactNode[] {
  return text.split(/(?<=[-_. ])/).flatMap((part, index) => (index === 0 ? [part] : [<wbr key={index} />, part]));
}

/** `.chip-size`, with no right padding when Remove follows (`.chip-size:has(+ .chip-remove)`). */
const status = recipe({
  base: "flex-none pr-2.5 whitespace-nowrap text-fg-muted [&:has(+button)]:pr-0",
  variants: {},
  defaults: {},
});

const ICONS = {
  image: PICTURE_PATHS,
  file: (
    <>
      <path d="M6 3h8l4 4v14H6z" />
      <path d="M14 3v4h4" />
    </>
  ),
  remove: <path d="M6 6l12 12M18 6L6 18" />,
} as const;

/** `.chips`: the picked files, one chip each, named by the caller ("Files to send"). */
function FileChipList({ children, ...rest }: Omit<ComponentProps<"ul">, "className" | "style"> & { "aria-label": string }) {
  return (
    <ul {...rest} className={list()}>
      {children}
    </ul>
  );
}

export type FileChipProps = {
  name: string;
  /** Its icon: a picture for an image, a page for any other file. */
  kind: "image" | "file";
  /** Its size, or how its upload stands ("uploading", "sent"). */
  status: string;
  /** Its upload is under way. */
  uploading?: boolean;
  /**
   * A picked picture's 44px thumbnail, in place of the icon: an `ImageViewer` (a raster image,
   * which opens the viewer) or an `ImageViewer.Still` (an SVG), `size="chip"`. None for any other file.
   */
  thumbnail?: ReactNode;
  /** Its `FileChip.Remove`, while it may still be removed. */
  children?: ReactNode;
};

/**
 * One picked file: its icon or its picture's thumbnail, its name (`FileName`), its size or upload
 * state, and its Remove. A thumbnail stands the chip
 * 52px (44px and the box's padding) on every width.
 */
function FileChipRoot({ name: fileName, kind, status: text, uploading = false, thumbnail, children }: FileChipProps) {
  return (
    <li className={chipBox({ look: uploading ? "uploading" : "line" })}>
      {thumbnail ?? (
        <LineIcon size={16} tone="accent">
          {ICONS[kind]}
        </LineIcon>
      )}
      <FileName fileName={fileName} kind={kind} />
      <span className={status()}>{text}</span>
      {children}
    </li>
  );
}

/** The chip's name: one line on a desktop, whole in its tooltip; on the phone as `stem` says. */
function FileName({ fileName, kind }: { fileName: string; kind: FileChipProps["kind"] }) {
  const [start, end] = split(fileName);
  const phone = kind === "image" ? "cut" : "whole";
  return (
    <span className={name()} title={fileName}>
      <span className={stem({ phone })} data-part="file-stem">
        {phone === "whole" ? breakable(start) : start}
      </span>
      {end ? <span className={extension()}>{end}</span> : null}
    </span>
  );
}

/** `.chip-remove`: the 44 by 42 cross (44 by 44 on the phone), named "Remove <file>". */
function Remove({ name: fileName, ...button }: Omit<ComponentProps<"button">, "className" | "style" | "type" | "children" | "aria-label" | "name"> & { name: string }) {
  const label = `Remove ${fileName}`;
  // Its name as a tooltip, as an `IconButton`'s (spec item 11).
  const { trigger, tooltip } = useTooltip<HTMLButtonElement>(label, { ...button, "aria-label": label });
  return (
    <>
      <button type="button" {...button} {...trigger} aria-label={label} className={bareIconControl({ look: "remove" })}>
        <LineIcon size={16}>{ICONS.remove}</LineIcon>
      </button>
      {tooltip}
    </>
  );
}

export const FileChip = Object.assign(FileChipRoot, { List: FileChipList, Remove });
