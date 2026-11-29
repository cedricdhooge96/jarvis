/**
 * A Tier in the provider's words (spec §3 "One vocabulary", §8.1): the engine speaks classes and
 * efforts (`c2/high`); the HUD shows the model's name from the snapshot's `classes` and the effort
 * ("sonnet, high"), and never names a model itself. The ladder's steps (§8.2) in order.
 * Pure: no React, no transport.
 */
import type { ClassLabels } from "../protocol/generated/ClassLabels";
import type { LadderStep } from "../protocol/generated/LadderStep";
import type { ModelClass } from "../protocol/generated/ModelClass";

/** The six ladder steps, lowest first (spec §8.2): a repository's floor and ceiling are two of them. */
export const STEPS: readonly LadderStep[] = ["c1/medium", "c2/medium", "c2/high", "c3/medium", "c3/high", "c4/high"];

const CLASSES: readonly ModelClass[] = ["c1", "c2", "c3", "c4"];

function isClass(word: string): word is ModelClass {
  return (CLASSES as readonly string[]).includes(word);
}

/** A class as the provider names it ("sonnet"); its own word when the snapshot gives no label. */
export function classWords(modelClass: ModelClass, classes: ClassLabels | null): string {
  const label = classes?.[modelClass];
  return label ? label : modelClass;
}

/**
 * A Tier as the HUD shows it: the class's label and the effort ("sonnet, high"). A cell whose
 * class has no label, and a word that is no cell, show as they came ("c2/high").
 */
export function tierWords(tier: string, classes: ClassLabels | null): string {
  const [modelClass = "", effort, ...rest] = tier.split("/");
  if (effort === undefined || rest.length > 0 || !isClass(modelClass) || !classes?.[modelClass]) {
    return tier;
  }
  return `${classWords(modelClass, classes)}, ${effort}`;
}

/**
 * The Item's Tier as the engine wrote it (`item.tier`: the cell the Item's kept session ran on,
 * else the next start's, the floor and ceiling applied, spec §8.5), and the rated one beside it
 * when they differ ("sonnet, high (rated opus, high)");
 * none before a rating. No clamp is worked out here: both cells are the engine's.
 */
export function startTierWords(tier: string | undefined, rated: string | undefined, classes: ClassLabels | null): string | null {
  if (tier === undefined) {
    return null;
  }
  const starts = tierWords(tier, classes);
  return rated === undefined || rated === tier ? starts : `${starts} (rated ${tierWords(rated, classes)})`;
}

/** Whether step `step` is above `other` on the ladder: by its place, never by its spelling. */
export function stepAbove(step: LadderStep, other: LadderStep): boolean {
  return STEPS.indexOf(step) > STEPS.indexOf(other);
}
