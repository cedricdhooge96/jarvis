import { useLayoutEffect, useRef, type ComponentProps, type KeyboardEvent } from "react";
import { FOCUS_RING_INSET } from "./focusRing";
import { PRESSED } from "./pressed";
import { recipe } from "./recipe";

/**
 * The row of tabs. `scroll`: on one line, scrolling sideways inside itself when they do not fit
 * (the phone), never the page. `wrap`: onto as many rows as they need, nothing scrolls (a repository's
 * pages on a phone, whose names would leave most tabs out of sight).
 */
const list = recipe({
  base: "flex max-w-full min-w-0",
  variants: {
    // `phoneScroll` (Ruling R43): one scrolling line on a phone, wrapped rows from the wide breakpoint up.
    flow: { scroll: "overflow-x-auto", wrap: "flex-wrap gap-1", phoneScroll: "overflow-x-auto wide:flex-wrap wide:gap-1 wide:overflow-visible" },
    // `line`: the tabs stand on one rule in the edge colour (board 4.1's dialog tabs).
    look: { box: "", line: "border-b border-edge" },
  },
  defaults: { flow: "scroll", look: "box" },
});

/**
 * One tab: `Segmented`'s look, the selected one in the accent on its tint, its edge over its
 * neighbours'. On one line each is joined to its neighbour (they share an edge line); wrapped they
 * stand apart. The ring goes inside, as the list clips.
 */
const tab = recipe({
  base: `relative min-h-11 shrink-0 cursor-pointer rounded-none border px-3 font-body text-sm/[normal] whitespace-nowrap ${PRESSED.accent} ${FOCUS_RING_INSET}`,
  variants: {
    state: {
      selected: "z-10 border-accent bg-accent-tint text-accent",
      rest: "border-edge bg-transparent text-fg-muted hover:z-10 hover:border-accent-dim hover:text-fg",
      // A tab not built yet (board P1-T-B's "Machines · later"): dim, never chosen, out of the tab order.
      later: "cursor-not-allowed border-edge bg-transparent text-fg-muted/60",
    },
    flow: { scroll: "not-first:-ml-px", wrap: "", phoneScroll: "max-wide:not-first:-ml-px" },
  },
  defaults: { state: "rest", flow: "scroll" },
});

/**
 * One tab of the `line` look (board 4.1's Paste links, Pick issues, Describe): mono capitals with no box, the selected
 * one in the accent over a 2px accent rule that covers the list's rule. 44px tall, so it is a touch target.
 */
const lineTab = recipe({
  base: `relative -mb-px min-h-11 shrink-0 cursor-pointer rounded-none border-0 border-b-2 bg-transparent px-4 font-mono text-xs/[normal] tracking-widest whitespace-nowrap uppercase ${PRESSED.accent} ${FOCUS_RING_INSET}`,
  variants: {
    state: {
      selected: "border-accent text-accent",
      rest: "border-transparent text-fg-muted hover:text-fg",
      later: "cursor-not-allowed border-transparent text-fg-muted/60",
    },
  },
  defaults: { state: "rest" },
});

/**
 * A tab's value and words; any `data-*` it carries goes on its button (a repository's `data-repo-tab`). `later`: a tab
 * that is not built yet, dim and disabled, which the arrows pass over (its words say when, "Flows · later").
 */
export type TabOption<V extends string> = { value: V; label: string; later?: boolean } & { [hook: `data-${string}`]: string };

export type TabsProps<V extends string> = Omit<ComponentProps<"div">, "className" | "style" | "role" | "children" | "onChange" | "ref" | "aria-label"> & {
  /** What the tabs choose between, which names the list. */
  label: string;
  value: V;
  /** Any number of options, in their order. */
  options: readonly TabOption<V>[];
  onValueChange(value: V): void;
  /**
   * `scroll` (default): one line that scrolls inside itself; `wrap`: as many rows as the tabs need; `phoneScroll`: one
   * scrolling line on a phone and wrapped rows from the wide breakpoint up (the flow tabs, Ruling R43).
   */
  flow?: "scroll" | "wrap" | "phoneScroll";
  /** `box` (default): joined boxes, `Segmented`'s look; `line`: mono capitals on one rule, the selected one underlined (board 4.1). */
  look?: "box" | "line";
};

/** The arrow keys move one live tab, wrapping; Home and End go to the first and the last live one. A `later` tab is passed over. */
function stepTo(key: string, index: number, live: readonly boolean[]): number | null {
  const count = live.length;
  const from = (start: number, step: number) => {
    for (let moved = 0, at = start; moved < count; moved += 1, at = (at + step + count) % count) {
      if (live[at]) {
        return at;
      }
    }
    return null;
  };
  switch (key) {
    case "ArrowRight":
      return from((index + 1) % count, 1);
    case "ArrowLeft":
      return from((index - 1 + count) % count, -1);
    case "Home":
      return from(0, 1);
    case "End":
      return from(count - 1, -1);
    default:
      return null;
  }
}

/**
 * A `tablist` for any number of entries (Settings' repositories), where `Segmented`'s two or three
 * cannot carry them: each a `tab` with `aria-selected`, the selected one the one tab stop; the
 * arrow keys, Home and End move the selection and the focus (selection follows focus). The panel is
 * the caller's.
 */
export function Tabs<V extends string>({ label, value, options, onValueChange, flow = "scroll", look = "box", ...div }: TabsProps<V>) {
  const listRef = useRef<HTMLDivElement>(null);
  // The one tab stop: the selected tab, else the first live one (a value no tab holds, a repository that left).
  const stop = options.some((each) => each.value === value && each.later !== true) ? value : options.find((each) => each.later !== true)?.value;

  // The selected tab inside the list's view, however it came to be selected: the list scrolls, never the page.
  useLayoutEffect(() => {
    const list = listRef.current;
    const selected = list?.querySelector<HTMLElement>("[role=tab][aria-selected=true]");
    if (!list || !selected) {
      return;
    }
    const box = list.getBoundingClientRect();
    const at = selected.getBoundingClientRect();
    if (at.left < box.left) {
      list.scrollLeft -= box.left - at.left;
    } else if (at.right > box.right) {
      list.scrollLeft += at.right - box.right;
    }
  }, [value]);

  function choose(next: V) {
    if (next !== value) {
      onValueChange(next);
    }
  }

  function onKeyDown(event: KeyboardEvent<HTMLButtonElement>, index: number) {
    const to = stepTo(
      event.key,
      index,
      options.map((each) => each.later !== true),
    );
    if (to === null) {
      return;
    }
    event.preventDefault();
    listRef.current?.querySelectorAll<HTMLButtonElement>("[role=tab]")[to]?.focus();
    choose(options[to]!.value);
  }

  return (
    <div
      ref={listRef}
      role="tablist"
      aria-label={label}
      aria-orientation="horizontal"
      {...div}
      // A row that scrolls sideways by design on a phone (Ruling R43): the sweep's no-sideways-scroll check passes it.
      data-scrolls={flow === "phoneScroll" ? "sideways" : undefined}
      className={list({ flow, look })}
    >
      {options.map(({ value: each, label: words, later = false, ...hooks }, index) => {
        const isSelected = each === value && !later;
        return (
          <button
            key={each}
            {...hooks}
            type="button"
            role="tab"
            aria-selected={isSelected}
            tabIndex={each === stop ? 0 : -1}
            disabled={later}
            className={look === "line" ? lineTab({ state: later ? "later" : isSelected ? "selected" : "rest" }) : tab({ state: later ? "later" : isSelected ? "selected" : "rest", flow })}
            onClick={() => choose(each)}
            onKeyDown={(event) => onKeyDown(event, index)}
          >
            {words}
          </button>
        );
      })}
    </div>
  );
}
