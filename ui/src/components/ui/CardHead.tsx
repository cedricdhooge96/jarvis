import type { ComponentProps, ReactNode } from "react";
import { recipe } from "./recipe";

/** The line: what names the card first, wrapping; `.Actions` takes the line's end. */
const head = recipe({ base: "flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1", variants: {}, defaults: {} });
const name = recipe({ base: "min-w-0 font-semibold [overflow-wrap:anywhere] text-fg", variants: {}, defaults: {} });
/** Muted mono words: a host's place; a long one breaks anywhere. */
const mono = recipe({ base: "min-w-0 font-mono text-xs [overflow-wrap:anywhere] text-fg-muted", variants: {}, defaults: {} });
/**
 * `end` (default): at the line's end. `row`: the same on a desktop; on a phone a line of their own, each button as wide
 * as its words and the room left shared out, so a short word ("Up") is still a 44px target (a machine's actions, issue #60).
 */
const actions = recipe({
  base: "ml-auto flex flex-wrap items-center gap-2",
  variants: { look: { end: "", row: "max-wide:basis-full max-wide:*:flex-[1_1_auto]" } },
  defaults: { look: "end" },
});

/** A tag: a small bordered mono word in capitals (LOCAL, SSH, IMPORTED, BUILT IN); a word, so no touch target's height. */
const tag = recipe({ base: "border border-edge px-1.5 font-mono text-xs tracking-widest text-fg-muted uppercase", variants: {}, defaults: {} });

type Span = Omit<ComponentProps<"span">, "className" | "style">;

/** The card's one line, its parts in order: `.Name`, its `.Tag`s and `.Mono` words, then `.Actions`. */
function CardHeadRoot({ children }: { children: ReactNode }) {
  return <div className={head()}>{children}</div>;
}

/** What the card is about (a host's name, a device's). */
function CardHeadName(props: Span) {
  return <span {...props} className={name()} />;
}

/** A short fact in capitals beside the name: a host's kind. */
function CardHeadTag(props: Span) {
  return <span {...props} className={tag()} />;
}

/** Muted mono words beside the name (a host's place). */
function CardHeadMono(props: Span) {
  return <span {...props} className={mono()} />;
}

/**
 * The card's buttons and links, at the line's end, wrapping under the words on a short line. `label` makes them one
 * group named by it (a machine's "Actions of build-box": Rescan, Up, Down and Test together, issue #60); `look` is
 * `actions`' above.
 */
function CardHeadActions({ label, look = "end", children, ...data }: { label?: string; look?: "end" | "row"; children: ReactNode } & { [key: `data-${string}`]: string }) {
  return label === undefined ? (
    <div {...data} className={actions({ look })}>
      {children}
    </div>
  ) : (
    <div {...data} role="group" aria-label={label} className={actions({ look })}>
      {children}
    </div>
  );
}

/**
 * The head line of a Settings card (Settings Task 8: one owner for the Settings cards' line): the name, tags and words, and the buttons at the end, wrapping on the phone.
 */
export const CardHead = Object.assign(CardHeadRoot, { Name: CardHeadName, Tag: CardHeadTag, Mono: CardHeadMono, Actions: CardHeadActions });
