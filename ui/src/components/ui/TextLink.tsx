import type { ReactNode } from "react";
import { openLink, type OpenLink } from "../../transport/opener";
import { outlinedLook } from "./Button";
import { followHandlers } from "./follow";
import { PRESSED } from "./pressed";
import { recipe } from "./recipe";

/** On the phone a 44px hit area at least, its text centred in it: the link's own box grows. */
const PHONE_BOX = "max-wide:inline-flex max-wide:min-h-11 max-wide:min-w-11 max-wide:items-center";

/**
 * On the phone the same 44px box, with negative block margins that take its extra height back: the box stays 44px
 * (the touch target, measured as the link itself), but the line it sits in keeps its height (a made part's `#51` in a
 * list line). The box reaches 12px over the lines above and below.
 */
const PHONE_TARGET = `${PHONE_BOX} max-wide:-my-3`;

/**
 * The base `a` colours and the accent's pressed look. `text` and `label` grow to the phone's 44px hit area; `label` is
 * board 6.1's link (`.lbl.cy`): mono capitals, no underline. `inline` keeps its 44px box but not its height in the line
 * (a link inside a list line).
 */
const textLink = recipe({
  base: PRESSED.accent,
  variants: { look: { text: PHONE_BOX, label: `${PHONE_BOX} font-mono text-xs tracking-widest uppercase no-underline`, inline: PHONE_TARGET } },
  defaults: { look: "text" },
});

export type TextLinkProps = {
  href: string;
  /** Opens the link outside the HUD; the webview never navigates. */
  open?: OpenLink;
  /**
   * `text` (default): a link in running text; `label`: mono capitals with no underline (the MERGE? card's links);
   * `inline`: a link inside a list line, its phone 44px box kept but not grown into the line; `button`: an outlined
   * button's look, a link that is a section's action (board 7.4's GET TAILSCALE).
   */
  look?: "text" | "label" | "inline" | "button";
  children: ReactNode;
};

/**
 * A plain link in running text (the request panel's repository, `.links a`): the base `a`
 * colours, no badge, a touch target on the phone. A click and a middle-click both go through `open`.
 */
function TextLinkRoot({ href, open = openLink, look = "text", children }: TextLinkProps) {
  return (
    <a href={href} className={look === "button" ? outlinedLook() : textLink({ look })} {...followHandlers(href, open)}>
      {children}
    </a>
  );
}

export type TextLinkDownloadProps = {
  /** A name that says more than the words (Save a copy of acme). */
  "aria-label"?: string;
  /** The caller's hooks (`data-action`), on the link itself. */
  [data: `data-${string}`]: string | undefined;
  /** The file's URL (a blob URL the HUD made); none while its bytes are on their way. */
  href: string | undefined;
  /** The file name the browser saves it under. */
  name: string;
  children: ReactNode;
  /** `link` (default): a link's colours; `button`: an outlined button's look, a dialog's one action (the image viewer's Save). */
  look?: "link" | "button";
};

/**
 * A link that saves a file (an attachment): the browser's own download, so no opener, with the
 * link's colours, phone hit area and pressed look. An image's thumbnail may be its words.
 */
function TextLinkDownload({ href, name, look = "link", children, ...attributes }: TextLinkDownloadProps) {
  return (
    <a {...attributes} href={href} download={name} className={look === "button" ? outlinedLook() : textLink()}>
      {children}
    </a>
  );
}

/** `TextLink` opens a link outside the HUD; `TextLink.Download` saves a file at a URL. */
export const TextLink = Object.assign(TextLinkRoot, { Download: TextLinkDownload });
