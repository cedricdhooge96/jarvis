import { Fragment, useId, type ComponentProps, type CSSProperties } from "react";
import { DESKTOP_HIVE, groundEdge, hexPoints, PHONE_HIVE, TAB_HEIGHT, type HiveGrid, type Slot, type TabBox } from "../../model/geometry";
import type { TerritoryCount } from "../../model/territory";
import { FOCUS_RING } from "./focusRing";
import { PRESSED } from "./pressed";
import { recipe } from "./recipe";
import { NARROW_ONLY, WIDE_ONLY } from "./shown";
import { TONES } from "./tones";

/*
 * An umbrella's territory in the hive (issue #45, design U1 "Territory"): one ground with one edge under its children's
 * cells (`Territory.Ground`), a tab over it that names the epic and opens its panel (`Territory.Tab`, a desktop's), and
 * its counts under the hive (`Territory.Counts`). The epic acts on nothing: none of them ever moves (no loop, no
 * transition), so the breathe and the orbit stay on the child that needs the user or that Jarvis works.
 */

/** One grid's ground: its tiles filled, clipped to themselves, and the edge where they meet the outside, 2px inside it. */
const groundOf = recipe({ base: "hive-ground", variants: { part: { "ground-wide": WIDE_ONLY, "ground-narrow": NARROW_ONLY } }, defaults: { part: "ground-wide" } });

function GroundOf({ ground, grid, part }: { ground: readonly Slot[]; grid: HiveGrid; part: "ground-wide" | "ground-narrow" }) {
  const clip = `${useId()}-${part}`;
  const tiles = ground.map((slot) => hexPoints(slot, grid));
  return (
    <svg className={groundOf({ part })} data-part={part} aria-hidden="true">
      <defs>
        <clipPath id={clip}>
          {tiles.map((points) => (
            <polygon key={points} points={points} />
          ))}
        </clipPath>
      </defs>
      {tiles.map((points) => (
        <polygon key={points} className="hive-ground-tile" data-part="tile" points={points} />
      ))}
      {/* Centred on the tiles' outer sides and clipped to them: half its width shows, inside, wherever a neighbour lies. */}
      <path className="hive-ground-edge" data-part="edge" d={groundEdge(ground, grid)} clipPath={`url(#${clip})`} />
    </svg>
  );
}

/** The ground under a territory's cells: at the desktop's slots on a desktop, at the phone's on a phone. Placed in `.hive-field`, before the cells. */
function Ground({ ground, phoneGround }: { ground: readonly Slot[]; phoneGround: readonly Slot[] }) {
  return (
    <>
      <GroundOf ground={ground} grid={DESKTOP_HIVE} part="ground-wide" />
      <GroundOf ground={phoneGround} grid={PHONE_HIVE} part="ground-narrow" />
    </>
  );
}

/** The tab: the ground's fill and edge, its words in mono capitals; selected, the selection's line (issue #34). Never a transition. */
const tab = recipe({
  base: `absolute left-(--x) top-(--y) w-(--w) h-(--h) flex items-center gap-1.5 border bg-territory-ground px-2.5 font-mono text-xs tracking-wider uppercase text-fg cursor-pointer ${FOCUS_RING} ${PRESSED.tint} ${WIDE_ONLY}`,
  variants: { selected: { no: "border-territory-edge hover:border-accent-hover", yes: "z-3 border-cell-selection ring-3 ring-cell-selection" } },
  defaults: { selected: "no" },
});

export type TabProps = Omit<ComponentProps<"button">, "className" | "style" | "type" | "onClick" | "aria-label"> & {
  /** Where it sits in the field (`hiveLayout`'s `TabBox`). */
  box: TabBox;
  /** The epic's short name (`E40`, `#40`), its title (cut with an ellipsis when it does not fit) and its progress (`2/6`). */
  name: string;
  title: string;
  progress: string;
  /** Its accessible name: the territory's whole words (`territoryWords().label`). */
  "aria-label": string;
  /** The epic's Item is the selected one. */
  selected: boolean;
  /** A press (click, tap, Enter or Space) opens the epic's panel. */
  onOpen(): void;
};

/** The territory's tab on a desktop (a phone's is its epic cell): a real button over the ground that opens the epic's panel. */
function Tab({ box, name, title, progress, selected, onOpen, ...button }: TabProps) {
  const style = { "--x": `${box.x}px`, "--y": `${box.y}px`, "--w": `${box.width}px`, "--h": `${TAB_HEIGHT}px` } as CSSProperties;
  return (
    <button type="button" {...button} aria-pressed={selected} className={tab({ selected: selected ? "yes" : "no" })} style={style} onClick={onOpen}>
      <span className="flex-none">{name}</span>
      <span className="flex-none" aria-hidden="true">
        ·
      </span>
      <span className="min-w-0 truncate" data-part="tab-title">
        {title}
      </span>
      <span className="flex-none" aria-hidden="true">
        ·
      </span>
      <span className="flex-none">{progress}</span>
    </button>
  );
}

export type CountsProps = {
  /** The epic's short name, first on the line. */
  name: string;
  /** Its counts (`territoryWords().counts`): each a word, a coloured one after its dot. */
  counts: readonly TerritoryCount[];
  /** The epic's words, for the button's name: "Open <label>". */
  label: string;
  /** A press opens the epic's panel: a phone's way to it, where no tab shows. */
  onOpen(): void;
};

/** The counts line's look: the artboard's muted mono line, no box; 14px and a 44px target on a phone. */
const COUNTS = `block w-full cursor-pointer text-left font-mono text-xs/normal text-fg-muted max-wide:min-h-11 max-wide:text-sm ${FOCUS_RING} ${PRESSED.tint}`;

/** The territory's counts under the hive (the artboard's line), a button that opens the epic; 44px tall on a phone. */
function Counts({ name, counts, label, onOpen }: CountsProps) {
  return (
    <button type="button" data-testid={`territory-counts-${name}`} aria-label={`Open ${label}`} className={COUNTS} onClick={onOpen}>
      {name}
      {counts.map((count) => (
        <Fragment key={count.key}>
          {" · "}
          <span className={`whitespace-nowrap ${count.tone === null ? "" : TONES[count.tone].text}`}>
            {count.tone === null ? null : <span data-part="dot" aria-hidden="true" className="mr-1 inline-block size-2 rounded-full bg-current align-middle" />}
            <span>{count.text}</span>
          </span>
        </Fragment>
      ))}
    </button>
  );
}

/** The parts of an umbrella's territory: `Territory.Ground`, `Territory.Tab`, `Territory.Counts`. */
export const Territory = { Ground, Tab, Counts };
