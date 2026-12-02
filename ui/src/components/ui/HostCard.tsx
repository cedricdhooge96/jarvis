import { createContext, use, useId, type ComponentProps, type ReactNode } from "react";
import type { HostTone } from "../../model/machines";
import { CardHead } from "./CardHead";
import { FoldToggle } from "./FoldToggle";
import { Label } from "./Label";
import { recipe } from "./recipe";
import { toneVariants } from "./tones";

/** The card: a bordered panel on the field colour; `danger` (a host that needs the user) takes the red edge and tint. */
const card = recipe({
  base: "flex min-w-0 flex-col gap-2 text-sm/[inherit] max-wide:text-sm",
  variants: {
    // `card`: a box of its own, on the page colour, red in danger. `inset`: the footer of a machine card (board 3.9),
    // only a rule above it, no box of its own; a host that needs the user tints it red.
    look: {
      "card-plain": "border border-edge bg-surface-page p-3",
      "card-danger": "border border-danger bg-danger-tint p-3",
      "inset-plain": "border-t border-edge pt-2",
      "inset-danger": "border-t border-danger bg-danger-tint p-2",
    },
  },
  defaults: { look: "card-plain" },
});

/** A fact on the head line: its caption in mono capitals, then its value in the mono face (board 3.9's "Clone folder ~/src"). */
const fact = recipe({ base: "flex min-w-0 items-baseline gap-2", variants: {}, defaults: {} });
const factValue = recipe({ base: "min-w-0 font-mono text-xs [overflow-wrap:anywhere] text-fg-muted max-wide:text-sm/[inherit]", variants: {}, defaults: {} });

/** The state's words: mono capitals in the state's tone. */
const state = recipe({
  base: "font-mono text-xs tracking-wider uppercase max-wide:text-sm/[inherit]",
  variants: { tone: toneVariants("text") },
  defaults: { tone: "progress" },
});

/** A fact beside the state (its clone count): muted whatever the state, never broken inside itself. */
const count = recipe({ base: "font-mono text-xs tracking-wider whitespace-nowrap text-fg-muted uppercase max-wide:text-sm/[inherit]", variants: {}, defaults: {} });

/** The open body: its columns side by side while they fit, each at least 18rem (a card two a line at 1440 stacks them), wrapping under one another. */
const body = recipe({ base: "flex flex-wrap gap-x-6 gap-y-4 border-t border-edge pt-3", variants: {}, defaults: {} });
// A grid, not a flex column: a field that grows along its row (a bare `TextField`) keeps its own height here.
const column = recipe({ base: "grid min-w-0 flex-1 basis-72 content-start gap-2", variants: {}, defaults: {} });

/** The reason: a red sentence that breaks anywhere (an ssh error names long hosts and paths). */
const reason = recipe({ base: "text-danger [overflow-wrap:anywhere]", variants: {}, defaults: {} });

type CardState = { expanded: boolean; onToggle(): void; bodyId: string };

const CardContext = createContext<CardState | null>(null);

function useCard(part: string): CardState {
  const shared = use(CardContext);
  if (shared === null) {
    throw new Error(`HostCard.${part} is used outside a HostCard`);
  }
  return shared;
}

export type HostCardProps = Omit<ComponentProps<"div">, "className" | "style"> & {
  /** `danger` while the host needs the user (unreachable, out of date). */
  tone: "plain" | "danger";
  /** `card` (default): a list item of its own; `inset`: inside a machine card (board 3.9), which names the machine. */
  frame?: "card" | "inset";
  /** Whether its body shows. */
  expanded: boolean;
  onToggle(): void;
};

/** One host's card, a list item of a `Pane.List`: `HostCard.Head`, then its reason, then `HostCard.Body` while open. */
function HostCardRoot({ tone, frame = "card", expanded, onToggle, children, ...div }: HostCardProps) {
  const bodyId = useId();
  const inner = (
    <CardContext value={{ expanded, onToggle, bodyId }}>
      <div {...div} className={card({ look: `${frame}-${tone}` })}>
        {children}
      </div>
    </CardContext>
  );
  return frame === "inset" ? inner : <li className="min-w-0">{inner}</li>;
}

export type HostCardHeadProps = {
  /** Its place in the hosts' order, from 1; none inside a machine card. */
  place?: number;
  /** The host's name; none inside a machine card, whose head names it. */
  name?: string;
  /** The toggle's name and attributes: it says what a press does, `aria-expanded` whether it is open; `word` shows after its box. */
  toggle: { label: string; word?: string } & { [data: `data-${string}`]: string };
  /** The kind's chip and the state, after the name. */
  children: ReactNode;
  /** The card's buttons, at the line's end, one group named "Actions of <machine>" (issue #60). */
  actions?: { machine: string; buttons: ReactNode };
};

/** The card's one line: the +/− toggle, the place, the name, what follows it, and the buttons. */
function HostCardHead({ place: at, name: shown, toggle, children, actions }: HostCardHeadProps) {
  const { expanded, onToggle, bodyId } = useCard("Head");
  return (
    <CardHead>
      <FoldToggle {...toggle} expanded={expanded} onToggle={onToggle} controls={bodyId} />
      {at === undefined ? null : <CardHead.Mono>{at}</CardHead.Mono>}
      {shown === undefined ? null : <CardHead.Name>{shown}</CardHead.Name>}
      {children}
      {actions ? (
        <CardHead.Actions label={`Actions of ${actions.machine}`} look="row" data-part="host-actions">
          {actions.buttons}
        </CardHead.Actions>
      ) : null}
    </CardHead>
  );
}

/** The kind's chip, in capitals: `CardHead`'s tag. */
function HostCardKind(props: Omit<ComponentProps<"span">, "className" | "style">) {
  return <CardHead.Tag {...props} />;
}

/** The state's words in its tone (green connected, red unreachable). */
function HostCardState({ tone, ...span }: Omit<ComponentProps<"span">, "className" | "style"> & { tone: HostTone }) {
  return <span {...span} className={state({ tone })} />;
}

/** A fact beside the state ("· 1 clone found"), muted, kept whole: it takes a line of its own rather than break. */
function HostCardCount(props: Omit<ComponentProps<"span">, "className" | "style">) {
  return <span {...props} className={count()} />;
}

/** A fact on the head line: its caption and its value ("Clone folder ~/src", "QA address localhost"). */
function HostCardFact({ label: caption, children, ...span }: Omit<ComponentProps<"span">, "className" | "style"> & { label: string }) {
  return (
    <span {...span} className={fact()}>
      <Label>{caption}</Label>
      <span className={factValue()}>{children}</span>
    </span>
  );
}

/** Why the host needs the user, a sentence under the head. */
function HostCardReason(props: Omit<ComponentProps<"p">, "className" | "style">) {
  return <p {...props} className={reason()} />;
}

/** The open card's columns; nothing while it is shut. */
function HostCardBody({ children }: { children: ReactNode }) {
  const { expanded, bodyId } = useCard("Body");
  return expanded ? (
    <div id={bodyId} className={body()}>
      {children}
    </div>
  ) : null;
}

/** One column of the body, under its caption. */
function HostCardColumn({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className={column()}>
      <Label as="p">{label}</Label>
      {children}
    </div>
  );
}

/**
 * A host's card in Settings' Hosts section (Settings Task 7): a head line with the +/− toggle,
 * the place, the name, its kind (`.Kind`) and state (`.State`) and its buttons; a reason under it
 * (`.Reason`); and, while open, its columns (`.Body`, `.Column`). Neither `Pane.Row` (no head nor
 * tone) nor `ListRow` (its whole head is one button, so no buttons beside it) carries it.
 */
export const HostCard = Object.assign(HostCardRoot, {
  Head: HostCardHead,
  Kind: HostCardKind,
  State: HostCardState,
  Count: HostCardCount,
  Fact: HostCardFact,
  Reason: HostCardReason,
  Body: HostCardBody,
  Column: HostCardColumn,
});
