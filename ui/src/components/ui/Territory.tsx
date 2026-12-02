import { Fragment } from "react";
import { DESKTOP_HIVE, GROUND_SCALE, hexPoints, PHONE_HIVE, type HiveGrid, type Slot } from "../../model/geometry";
import type { TerritoryCount } from "../../model/territory";
import { FOCUS_RING } from "./focusRing";
import { PRESSED } from "./pressed";
import { recipe } from "./recipe";
import { NARROW_ONLY, WIDE_ONLY } from "./shown";
import { TONES } from "./tones";

/*
 * An umbrella's territory in the hive (issue #45; since issue #63 the "Flower", board P5-Flower): one ground under its
 * epic cell and its children's cells (`Territory.Ground`), and its counts under the hive (`Territory.Counts`). The epic
 * cell itself is a `HexCell` of kind `epic`. The epic acts on nothing: neither part ever moves (no loop, no transition),
 * so the breathe and the orbit stay on the child that needs the user or that Jarvis works.
 */

/** One grid's ground: a hex per tile, `GROUND_SCALE` times its tile, so the tiles of one ground merge. */
const groundOf = recipe({ base: "hive-ground", variants: { part: { "ground-wide": WIDE_ONLY, "ground-narrow": NARROW_ONLY } }, defaults: { part: "ground-wide" } });

function GroundOf({ ground, grid, part }: { ground: readonly Slot[]; grid: HiveGrid; part: "ground-wide" | "ground-narrow" }) {
  return (
    <svg className={groundOf({ part })} data-part={part} aria-hidden="true">
      {ground.map((slot) => {
        const points = hexPoints(slot, grid, GROUND_SCALE);
        return <polygon key={points} className="hive-ground-tile" data-part="tile" points={points} />;
      })}
    </svg>
  );
}

/** The ground under a territory's epic and its children: at the desktop's slots on a desktop, at the phone's on a phone. Placed in `.hive-field`, before the cells. */
function Ground({ ground, phoneGround }: { ground: readonly Slot[]; phoneGround: readonly Slot[] }) {
  return (
    <>
      <GroundOf ground={ground} grid={DESKTOP_HIVE} part="ground-wide" />
      <GroundOf ground={phoneGround} grid={PHONE_HIVE} part="ground-narrow" />
    </>
  );
}

export type CountsProps = {
  /** The epic's short name, first on the line. */
  name: string;
  /** Its counts (`territoryWords().counts`): each a word, a coloured one after its dot. */
  counts: readonly TerritoryCount[];
  /** The epic's words, for the button's name: "Open <label>". */
  label: string;
  /** A press opens the epic's panel, as its cell does. */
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

/** The parts of an umbrella's territory: `Territory.Ground`, `Territory.Counts`. */
export const Territory = { Ground, Counts };
