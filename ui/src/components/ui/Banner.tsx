import type { ComponentProps, ReactNode, Ref } from "react";
import { recipe } from "./recipe";

/**
 * `.banner`: a framed message on its tone's tint. `place: "hud"` puts it in the HUD grid's
 * `banner` area; left out (a refusal list inside a dialog section) it
 * takes no cell. As a `div` it is a frame for several lines (the engine banner's headline, stderr
 * and Restart), stacked.
 */
const banner = recipe({
  base: "border px-3 py-2.5 text-fg",
  variants: {
    tone: {
      danger: "border-danger bg-danger-tint",
      attention: "border-attention bg-attention-tint",
      progress: "border-accent-dim bg-progress-tint",
      held: "border-state-held bg-state-held-tint",
      news: "border-accent bg-surface-panel",
    },
    as: {
      p: "",
      div: "flex flex-col gap-2",
    },
    place: {
      none: "",
      hud: "[grid-area:banner]",
    },
  },
  defaults: { tone: "danger", as: "p", place: "none" },
});

/** A banner's icon in its tone's colour, the frame's. */
const iconInk = recipe({
  base: "mt-0.5 flex flex-none",
  variants: { tone: { danger: "text-danger", attention: "text-attention", progress: "text-accent", held: "text-state-held", news: "text-accent" } },
  defaults: { tone: "danger" },
});

export type BannerProps = Omit<ComponentProps<"div">, "className" | "style" | "role" | "ref"> & {
  /**
   * `progress` passes on its own, `attention` waits on the user, `danger` needs the user, `held` is work Jarvis holds
   * (the pause, D6), `news` says what happened while the user was away (board 7.1's strip, D8).
   */
  tone: "danger" | "attention" | "progress" | "held" | "news";
  role?: "status" | "alert";
  /** `p` for one message, `div` for a frame of several lines. */
  as?: "p" | "div";
  /** `hud` takes the HUD grid's one banner slot (Ruling 14d); none by default. */
  place?: "hud";
  ref?: Ref<HTMLElement>;
  /** An icon before the words, in a row (boards R.6 and R.8's `.ban`: the warning triangle); none by default. */
  icon?: ReactNode;
};

/**
 * A status message: the notice banner and the engine banner's frame, which take the HUD grid's
 * banner row (`place="hud"`, one banner at a time, `shownBanner`), and a section's refusal list
 * (`ReasonList`).
 */
function BannerRoot({ tone, role = "status", as: Tag = "p", place, ref, icon, children, ...rest }: BannerProps) {
  return (
    <Tag ref={ref as Ref<HTMLDivElement>} role={role} {...rest} className={banner({ tone, as: Tag, place: place ?? "none" })}>
      {icon === undefined ? (
        children
      ) : (
        // The icon wears its tone's ink (R.6's and R.8's gold triangle) and keeps its own size; its top sits on the first
        // line's, 2px down as the boards draw it.
        <span className="flex items-start gap-2.5">
          <span className={iconInk({ tone })}>{icon}</span>
          <span>{children}</span>
        </span>
      )}
    </Tag>
  );
}

/**
 * A `div` banner's line and its buttons side by side on a desktop, stacked on the phone (each part
 * the banner's width, a button too): the engine banner's headline, message and Restart, a remote
 * tab's new Questions and Dismiss.
 */
function BannerRow(props: Omit<ComponentProps<"div">, "className" | "style">) {
  return <div {...props} className="flex flex-wrap items-center gap-x-4 gap-y-2 max-wide:flex-col max-wide:items-stretch" />;
}

/**
 * A `div` banner's head line on every width: `lead` (its caption) takes the room left, its buttons stay together at the
 * line's end and never stack under it (board 7.1's next-day strip: the caption, Show and ✕; the words on the next line).
 */
function BannerBar({ lead, children, ...div }: Omit<ComponentProps<"div">, "className" | "style"> & { lead: ReactNode }) {
  return (
    <div {...div} className="flex items-center gap-2">
      <div className="min-w-0 flex-1">{lead}</div>
      {children}
    </div>
  );
}

export const Banner = Object.assign(BannerRoot, { Row: BannerRow, Bar: BannerBar });
