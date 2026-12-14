import type { ReactNode } from "react";
import { recipe } from "./recipe";

/**
 * A 24-unit line drawing in the current colour, round caps
 * and joins, hidden from assistive technology (the control around it carries the name). `accent`
 * is the attachment chip's file icon (`.chip > .icon`).
 */
const lineIcon = recipe({
  base: "flex-none fill-none stroke-current stroke-[1.8] [stroke-linecap:round] [stroke-linejoin:round]",
  variants: { tone: { inherit: "", accent: "text-accent" } },
  defaults: { tone: "inherit" },
});

export type LineIconProps = {
  /** Its width and height in pixels: 16 in a chip or a label, 20 on the paperclip, 22 in an `IconButton` of the header. */
  size: 16 | 20 | 22;
  tone?: "inherit" | "accent";
  /** The paths, in the 24 by 24 box. */
  children: ReactNode;
};

/** A line icon. */
export function LineIcon({ size, tone = "inherit", children }: LineIconProps) {
  return (
    <svg className={lineIcon({ tone })} width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
      {children}
    </svg>
  );
}

/** The back chevron, 20px: a page's Back in its head bar (Settings on the phone). */
export function BackIcon() {
  return (
    <LineIcon size={20}>
      <path d="M15 5l-7 7 7 7" />
    </LineIcon>
  );
}

/** The close cross, 20px: a dialog's ✕ beside its title (board 4.1's Add work). */
export function CloseIcon() {
  return (
    <LineIcon size={20}>
      <path d="M6 6l12 12M18 6L6 18" />
    </LineIcon>
  );
}

/** The speaker's body, the sound icons' common part. */
const SPEAKER = <path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z" />;

/**
 * The sound button's speaker, 22px, in each state of the sound (`SoundState`): `on` with its waves,
 * `off` struck by a cross, `waiting` (on, but a browser still blocks audio) with three dots, never the waves.
 */
export function SoundIcon({ state }: { state: "on" | "off" | "waiting" }) {
  return (
    <LineIcon size={22}>
      {SPEAKER}
      {state === "on" ? (
        <>
          <path d="M15.5 9.5a3.5 3.5 0 010 5" />
          <path d="M18 7a7 7 0 010 10" />
        </>
      ) : state === "off" ? (
        <path d="M16 9.5l5 5M21 9.5l-5 5" />
      ) : (
        <path d="M15 12h.01M18 12h.01M21 12h.01" strokeWidth="2.2" />
      )}
    </LineIcon>
  );
}

/** The notifications button's bell, 22px: struck through when the user turned notifications off. */
export function BellIcon({ state }: { state: "on" | "off" }) {
  return (
    <LineIcon size={22}>
      <path d="M6 16.5V11a6 6 0 0112 0v5.5l1.5 2h-15z" />
      <path d="M10 20.5a2 2 0 004 0" />
      {state === "off" ? <path d="M4 4l16 16" /> : null}
    </LineIcon>
  );
}

/**
 * The cog, 16px: a batch chip's menu (issue #35), drawn as the header's Settings cog is, so the two read as settings.
 */
export function CogIcon() {
  return (
    <LineIcon size={16}>
      <polygon points="10.19,4.62 10.51,2.11 13.49,2.11 13.81,4.62 15.94,5.50 17.93,3.95 20.05,6.07 18.50,8.06 19.38,10.19 21.89,10.51 21.89,13.49 19.38,13.81 18.50,15.94 20.05,17.93 17.93,20.05 15.94,18.50 13.81,19.38 13.49,21.89 10.51,21.89 10.19,19.38 8.06,18.50 6.07,20.05 3.95,17.93 5.50,15.94 4.62,13.81 2.11,13.49 2.11,10.51 4.62,10.19 5.50,8.06 3.95,6.07 6.07,3.95 8.06,5.50" />
      <circle cx="12" cy="12" r="3.2" />
    </LineIcon>
  );
}

/** The lock, 16px: a permission card's label, and a Settings section a remote client only reads. */
export function LockIcon() {
  return (
    <LineIcon size={16}>
      <rect x="5" y="11" width="14" height="10" />
      <path d="M8 11V8a4 4 0 018 0v3" />
      <path d="M12 15v2" />
    </LineIcon>
  );
}

/** The warning triangle, 16px: a gold banner's lead (boards R.6's stale draft and R.8's take-over warning). */
export function WarningIcon() {
  return (
    <LineIcon size={16}>
      <path d="M12 3l9.75 18h-19.5z M12 9.75v5.25 M12 17.4v1.2" />
    </LineIcon>
  );
}
