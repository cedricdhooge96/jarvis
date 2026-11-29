import { createContext, use, useEffect, useId, useRef, useState, type ComponentProps, type ReactNode } from "react";
import { Button } from "./Button";
import { FOCUS_RING_INSET } from "./focusRing";
import { PRESSED } from "./pressed";
import { recipe } from "./recipe";

/**
 * The box the entries sit in. `list`: one list, an edge around it, a rule between the rows (D13 U3 B). `grid`: two
 * entries to a row, each its own box, 6px apart (P3 D2, L3 B: the open "+ Add reviewer" stays short on a phone).
 */
const list = recipe({
  base: "m-0 list-none p-0",
  variants: { look: { list: "flex flex-col border border-edge bg-surface-field", grid: "grid w-full grid-cols-2 gap-1.5" } },
  defaults: { look: "list" },
});

const entry = recipe({
  base: "",
  variants: { look: { list: "border-t border-edge first:border-t-0", grid: "flex" } },
  defaults: { look: "list" },
});

/**
 * One entry. `list`: a whole row you press, 36px on a desktop and 44px on a phone (a touch target). `grid`: board L3 B's
 * `.btn.dim`, 44px on every width, its words muted and left, lit on hover.
 */
const item = recipe({
  base: `flex w-full cursor-pointer items-center text-left font-mono ${PRESSED.tint} ${FOCUS_RING_INSET}`,
  variants: {
    look: {
      list: "min-h-9 border-0 bg-transparent px-3 py-1.5 text-sm text-fg max-wide:min-h-11 hover:not-disabled:not-aria-disabled:text-accent-hover",
      // An entry that removes something (a user flow's Delete flow, Ruling R5 of P4): the danger tone.
      "list-danger": "min-h-9 border-0 bg-transparent px-3 py-1.5 text-sm text-danger max-wide:min-h-11 hover:not-disabled:not-aria-disabled:text-danger",
      grid: "min-h-11 border border-edge bg-transparent px-2.5 py-1 text-xs text-fg-muted hover:not-disabled:not-aria-disabled:border-fg-muted hover:not-disabled:not-aria-disabled:text-fg",
    },
  },
  defaults: { look: "list" },
});

const PickContext = createContext<{ close(): void; look: "list" | "grid" } | null>(null);

export type PickListProps = {
  /** `list` (default): one compact list; `grid`: two entries to a row, each a 44px box (the Review group's "+ Add reviewer", P3 D2). */
  look?: "list" | "grid";
  /** The words of the button that opens the list ("+ Add reviewer"); it names the list too. */
  trigger: string;
  /** The `data-action` of that button, for the caller's hooks. */
  action: string;
  /** The `data-part` of the list. */
  part: string;
  /** `PickList.Item`s. */
  children: ReactNode;
};

/**
 * A button that opens one compact list of entries (the Review group's "+ Add reviewer"): a pick runs the entry's action and
 * closes the list; so do Escape (which the dialog around it does not take as its own) and a press outside it. The first
 * entry takes the focus when the list opens, and the button when Escape closes it.
 */
function PickListRoot({ look = "list", trigger, action, part, children }: PickListProps) {
  const [open, setOpen] = useState(false);
  const listId = useId();
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const element = root.current;
    if (!open || element === null) {
      return;
    }
    element.querySelector<HTMLElement>(`#${CSS.escape(listId)} button`)?.focus();
    // Native listeners, not React's. The dialog around the list hears Escape on the document, so this one takes it first,
    // in the capture phase wherever the focus is, and the dialog leaves a key whose default is prevented to it.
    const escaped = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !event.isComposing) {
        event.preventDefault();
        setOpen(false);
        element.querySelector<HTMLElement>("[aria-controls]")?.focus();
      }
    };
    const outside = (event: PointerEvent) => {
      if (event.target instanceof Node && !element.contains(event.target)) {
        setOpen(false);
      }
    };
    document.addEventListener("keydown", escaped, true);
    document.addEventListener("pointerdown", outside);
    return () => {
      document.removeEventListener("keydown", escaped, true);
      document.removeEventListener("pointerdown", outside);
    };
  }, [open, listId]);
  return (
    <PickContext value={{ close: () => setOpen(false), look }}>
      <div ref={root} className="flex flex-col items-start gap-2">
        <Button variant="dim" aria-expanded={open} aria-controls={listId} data-action={action} onClick={() => setOpen((was) => !was)}>
          {trigger}
        </Button>
        {open ? (
          <ul id={listId} aria-label={trigger} data-part={part} className={list({ look })}>
            {children}
          </ul>
        ) : null}
      </div>
    </PickContext>
  );
}

export type PickListItemProps = Omit<ComponentProps<"button">, "className" | "style" | "onClick" | "type"> & {
  /** What the pick does; the list closes after it. */
  onPick(): void;
  /** `danger`: an entry that removes something, in the danger tone (a `list` only). */
  tone?: "plain" | "danger";
  [data: `data-${string}`]: string | undefined;
};

/** One entry of a `PickList`. */
function PickListItem({ onPick, tone = "plain", children, ...button }: PickListItemProps) {
  const pick = use(PickContext);
  if (pick === null) {
    throw new Error("PickList.Item is used outside a PickList");
  }
  return (
    <li className={entry({ look: pick.look })}>
      <button
        {...button}
        type="button"
        className={item({ look: tone === "danger" && pick.look === "list" ? "list-danger" : pick.look })}
        onClick={() => {
          onPick();
          pick.close();
        }}
      >
        {children}
      </button>
    </li>
  );
}

export const PickList = Object.assign(PickListRoot, { Item: PickListItem });
