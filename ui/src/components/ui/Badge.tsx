import type { ComponentProps } from "react";
import type { Link } from "../../protocol/generated/Link";
import { openLink, type OpenLink } from "../../transport/opener";
import { followHandlers } from "./follow";
import { recipe } from "./recipe";
import { FOCUS_RING } from "./focusRing";
import { PRESSED } from "./pressed";

/** `.badge`: a small link chip on the cyan tint, 44px tall on the phone (a touch target). */
const badge = recipe({
  base: `inline-flex min-h-7 max-wide:min-h-11 items-center gap-1.5 border border-edge bg-accent-tint px-2 text-xs text-fg no-underline hover:border-accent hover:text-fg ${PRESSED.tint} ${FOCUS_RING}`,
  variants: {},
  defaults: {},
});

/** Its parts: `.badge-kind`, the number, `.badge-note` and `.badge-arrow`; the kind and note 14px on the phone (no text under 12px there). */
const KIND = "font-mono text-xs tracking-widest text-accent uppercase max-wide:text-sm";
const NUMBER = "font-mono";
const NOTE = "border-l border-edge pl-1.5 font-mono text-xs tracking-widest text-fg-muted uppercase max-wide:text-sm";
const ARROW = "flex-none fill-none stroke-accent stroke-[1.4]";

const NUMBERED = /^(.*?)\s*(#\d+)\s*(.*)$/;

export type BadgeProps = Omit<ComponentProps<"a">, "className" | "style" | "href" | "children" | "onClick" | "onAuxClick"> & {
  link: Link;
  /** Opens the link outside the HUD; the webview never navigates. */
  open?: OpenLink;
};

/**
 * One link's badge: "PR #5072 (components, merged)" splits into its kind, its number and a
 * note; a label with no number shows whole with an arrow. A
 * click and a middle-click both go through `open`; the `href` stays for assistive technology.
 */
export function Badge({ link, open = openLink, ...anchor }: BadgeProps) {
  const label = link.label;
  const match = NUMBERED.exec(label);
  const note = match?.[3]?.replace(/^\((.*)\)$/, "$1") ?? "";
  return (
    <a
      aria-label={label}
      {...anchor}
      className={badge()}
      href={link.url}
      {...followHandlers(link.url, open)}
    >
      {match ? (
        <>
          {match[1] ? (
            <span className={KIND} aria-hidden="true">
              {match[1]}
            </span>
          ) : null}
          <span className={NUMBER} aria-hidden="true">
            {match[2]}
          </span>
          {note ? (
            <span className={NOTE} aria-hidden="true">
              {note}
            </span>
          ) : null}
        </>
      ) : (
        <>
          <span className={KIND} aria-hidden="true">
            {label}
          </span>
          <svg className={ARROW} width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
            <path d="M2 8L8 2M3.5 2H8v4.5" />
          </svg>
        </>
      )}
    </a>
  );
}
