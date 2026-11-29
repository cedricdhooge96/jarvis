import { useRef, useState } from "react";
import { Button } from "./Button";
import { Dialog } from "./Dialog";
import { FOCUS_RING } from "./focusRing";
import { LineIcon } from "./LineIcon";
import { PRESSED } from "./pressed";
import { recipe } from "./recipe";
import { TextLink } from "./TextLink";
import { useTooltip } from "./Tooltip";

/**
 * A picture's thumbnail box: 72px as a tile (a sent attachment, `size-18`), 44px in a picked
 * file's chip (`size-11`, a touch target), edged in the line colour. The trigger's box is the
 * button, its image filling it; a still thumbnail's is the image itself.
 */
const box = recipe({
  base: "block flex-none border border-edge bg-surface-field",
  variants: { size: { tile: "size-18", chip: "size-11" } },
  defaults: { size: "tile" },
});

/** The trigger's own part: a button with the library's ring and pressed look, edged in the accent on hover. */
const trigger = `cursor-pointer p-0 hover:border-accent ${PRESSED.tint} ${FOCUS_RING}`;

/** The picture inside its box, cropped to fill it. */
const fill = recipe({ base: "block size-full object-cover", variants: {}, defaults: {} });

/** The icon a thumbnail shows when its bytes are no image this window decodes. */
const iconPlace = recipe({ base: "grid size-full place-items-center", variants: {}, defaults: {} });

/** The head's title: wraps anywhere, so a long file name never runs past Close. */
const titlePlace = recipe({ base: "min-w-0 [overflow-wrap:anywhere]", variants: {}, defaults: {} });

/** The image in the viewer's main, centred, at its natural size while it fits and fitted to the main when it does not. */
const stage = recipe({ base: "flex h-full items-center justify-center", variants: {}, defaults: {} });
const shown = recipe({ base: "block max-h-full max-w-full object-contain", variants: {}, defaults: {} });

/** The viewer's foot: Save at the end of the row, under a rule. */
const foot = recipe({ base: "flex justify-end border-t border-edge px-5 py-2", variants: {}, defaults: {} });

/** The picture icon's paths: an image's file chip, and a thumbnail whose bytes do not decode. */
export const PICTURE_PATHS = (
  <>
    <rect x="3" y="4" width="18" height="16" />
    <path d="M3 16l5-5 4 4 3-3 6 6" />
  </>
);

export type ImageViewerProps = {
  /**
   * The picture's URL (a blob URL the HUD made). Required: while the bytes are on their way, or
   * while they upload, the caller shows `ImageViewer.Still`, so no open viewer is taken away under
   * the user when the read fails or the send clears the file.
   */
  src: string;
  /** The file's name: the image's text, the viewer's title and the name Save saves it under. */
  name: string;
  /** `tile`, 72px (a sent attachment); `chip`, 44px (a picked file's chip). */
  size: "tile" | "chip";
};

/**
 * A raster image's thumbnail, a button named "View <name>", that opens the image viewer: a `viewer`
 * `Dialog` (a `page`, the whole window below the wide breakpoint) titled by the file's name, the
 * image at its natural size and fitted to the window, and
 * Save (`TextLink.Download`, today's download). Escape, Close and a close the browser makes (the
 * phone's Back) close it, and the focus goes back to the thumbnail. Bytes that do not decode as an
 * image turn the thumbnail into a picture icon, and the viewer says so in place of the image; Save
 * stays. Only a raster image takes it (`pictureOf`, `viewer`); an SVG's is `ImageViewer.Still`.
 * It holds no form, so it can sit inside another dialog's (the add dialog's chips).
 */
function ImageViewerRoot({ src, name, size }: ImageViewerProps) {
  const [open, setOpen] = useState(false);
  // The URL whose bytes did not decode: derived per URL, so new bytes are tried again.
  const [failed, setFailed] = useState<string | null>(null);
  const opener = useRef<HTMLButtonElement>(null);
  const refused = failed === src;
  const fail = () => setFailed(src);
  // A picture with no words: its name shows as a tooltip, as an icon button's (spec item 11).
  const label = `View ${name}`;
  const tip = useTooltip<HTMLButtonElement>(label, { "aria-label": label });
  return (
    <>
      <button ref={opener} type="button" aria-haspopup="dialog" aria-label={label} {...tip.trigger} onClick={() => setOpen(true)} className={`${box({ size })} ${trigger}`}>
        {refused ? (
          <span className={iconPlace()}>
            <LineIcon size={16} tone="accent">
              {PICTURE_PATHS}
            </LineIcon>
          </span>
        ) : (
          <img className={fill()} src={src} alt={name} loading="lazy" onError={fail} />
        )}
      </button>
      {tip.tooltip}
      <Dialog open={open} onClose={() => setOpen(false)} returnFocus={opener} size="viewer" data-part="image-viewer">
        <Dialog.Head>
          <div className={titlePlace()}>
            <Dialog.Title>{name}</Dialog.Title>
          </div>
          <Button data-action="close-viewer" onClick={() => setOpen(false)}>
            Close
          </Button>
        </Dialog.Head>
        <Dialog.Main>
          {!open ? null : refused ? (
            <Dialog.Error>{`${name} cannot be shown: its bytes are not an image this window can read.`}</Dialog.Error>
          ) : (
            <div className={stage()}>
              <img className={shown()} src={src} alt={name} onError={fail} />
            </div>
          )}
        </Dialog.Main>
        <Dialog.Foot>
          <div className={foot()}>
            <TextLink.Download href={src} name={name} look="button" data-action="save-image">
              Save
            </TextLink.Download>
          </div>
        </Dialog.Foot>
      </Dialog>
    </>
  );
}

export type ImageViewerStillProps = {
  /** The picture's URL; none while its bytes are on their way. */
  src: string | undefined;
  /** The file's name, the image's text. */
  name: string;
  size: "tile" | "chip";
};

/**
 * A thumbnail that opens nothing, in the same box: an SVG's (an `<img>` runs no script; an SVG
 * shown on its own could, so it never reaches the viewer: `pictureOf`, `still`), and a raster
 * image's while its bytes are on their way or it uploads.
 */
function Still({ src, name, size }: ImageViewerStillProps) {
  return <img className={`${box({ size })} object-cover`} src={src} alt={name} loading="lazy" />;
}

/** `ImageViewer` is a raster image's thumbnail and its viewer; `ImageViewer.Still` an SVG's thumbnail alone. */
export const ImageViewer = Object.assign(ImageViewerRoot, { Still });
