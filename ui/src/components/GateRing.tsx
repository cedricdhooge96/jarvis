import type { GateWord } from "../protocol/generated/GateWord";
import { GATE_RINGS, gateArcPaths, type GateRingSize } from "../model/geometry";
import type { GateWords } from "../model/types";

/**
 * Each gate word's arc colour (board 0.1): a pass green, a running gate cyan (and it crawls, `is-run`), a gate that
 * waits or is stale slate, a gate not read slate-deep, a fail red. Complete static strings of semantic tokens.
 */
const ARC_CLASS: Record<GateWord, string> = {
  ok: "gate-arc stroke-success",
  run: "gate-arc is-run stroke-progress",
  wait: "gate-arc stroke-state-held",
  stale: "gate-arc stroke-state-held",
  na: "gate-arc stroke-gate-off",
  red: "gate-arc stroke-danger",
  conflict: "gate-arc stroke-danger",
  changes: "gate-arc stroke-danger",
  differs: "gate-arc stroke-danger",
};

export type GateRingProps = {
  /** The PR's four gate words: no conflict, checks, review, design. */
  words: GateWords;
  /**
   * `big`: the next move's ring under the reactor. `small`: the same in a narrow Run column (Ruling 2-R32). `mini`: a
   * PR · CI cell's ring, or the phone's gates line.
   */
  kind: keyof typeof GATE_RINGS;
  /** The ring's accessible name (`gateLabel`). Without one the ring is decoration: its cell's name says the gates. */
  label?: string;
};

/**
 * The gate ring: one arc per gate, clockwise from the top, with no track, halo or draw-in (R19). An arc's stroke is
 * its ring's width in px at any drawn size (`non-scaling-stroke`). A running arc crawls, dashed `3 2`; it stands still
 * with reduced motion.
 */
export function GateRing({ words, kind, label }: GateRingProps) {
  const ring: GateRingSize = GATE_RINGS[kind];
  const paths = gateArcPaths(ring);
  const name = label === undefined ? { "aria-hidden": true } : { role: "img", "aria-label": label };
  return (
    <svg className="gate-ring" viewBox={`0 0 ${ring.size} ${ring.size}`} strokeWidth={ring.stroke} data-ring={kind} {...name}>
      {words.map((word, index) => (
        <path
          key={`${index}-${word}`}
          className={ARC_CLASS[word]}
          data-gate={index + 1}
          data-word={word}
          d={paths[index]}
          vectorEffect="non-scaling-stroke"
        />
      ))}
    </svg>
  );
}
