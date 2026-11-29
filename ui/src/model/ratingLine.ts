/**
 * The Item panel's line after the rating (board 4.5, Ruling R48; spec §5.4: "one line: size, risk, the proposed flow,
 * the model and the machine"): "size small · risk low · flow Feature (proposed) · model sonnet · machine WSL Ubuntu".
 * It reads the rating's signals (`item.rating.signals`, which the HUD read before only on an old gate's row), the Tier
 * the Item would start on and the machine already chosen for it; it never works out the dispatch's choice of machine.
 * Pure: no React, no transport.
 */
import type { ClassLabels } from "../protocol/generated/ClassLabels";
import type { HostName } from "../protocol/generated/HostName";
import type { Item } from "../protocol/generated/Item";
import type { ModelClass } from "../protocol/generated/ModelClass";
import type { ItemId } from "../protocol/generated/ItemId";
import { awaitsAnswer, type StoredQuestion } from "./types";
import { RISK_WORDS, SIZE_WORDS } from "./startCard";
import { classWords } from "./tiers";

const MODEL_CLASSES: ReadonlySet<string> = new Set<ModelClass>(["c1", "c2", "c3", "c4"]);

export type RatingLineFacts = {
  /** The provider's words per model class (the snapshot's `classes`). */
  classes: ClassLabels | null;
  /** The machine the open start card's row names for the Item; null: no open card lists it, or none holds its clone. */
  rowHost: HostName | null;
  /** The name of the Item's flow in its repository (`itemFlowName`); absent: Feature, the flow before the proposal. */
  flowName?: string;
  /** The user picked that flow (`flowPickedByUser`): no "(proposed)" (Task 16 M-4). */
  picked?: boolean;
};

/** The model of a Tier ("c2/high"): its class in the provider's words ("sonnet"); a word that is no cell as it came. */
function modelOf(tier: string, classes: ClassLabels | null): string {
  const [modelClass = tier] = tier.split("/");
  return MODEL_CLASSES.has(modelClass) ? classWords(modelClass as ModelClass, classes) : modelClass;
}

/**
 * The line, while the Item waits to start after its rating (a `todo` with a Tier and no Worker); null before the rating
 * and once it started (the panel's Tier line says the rest). The size and risk need the rater's signals; the machine is
 * the one the start card's row chose (`startOn.host`), else the one the open start card names; the flow is the Item's
 * (`flowName`: the engine's proposal, or the user's pick before the start), proposed.
 */
export function ratingLine(item: Pick<Item, "class" | "tier" | "rating" | "startOn" | "worker">, { classes, rowHost, flowName = "Feature", picked = false }: RatingLineFacts): string | null {
  if (item.class !== "todo" || item.tier === undefined || item.worker !== null) {
    return null;
  }
  const signals = item.rating?.signals;
  const machine = item.startOn?.host ?? rowHost;
  return [
    ...(signals ? [`size ${SIZE_WORDS[signals.size]}`, `risk ${RISK_WORDS[signals.risk]}`] : []),
    picked ? `flow ${flowName}` : `flow ${flowName} (proposed)`,
    `model ${modelOf(item.startOn?.tier ?? item.tier, classes)}`,
    ...(machine ? [`machine ${machine}`] : []),
  ].join(" · ");
}

/** The machine an open start card's row names for `item` (the engine's choice for the row); null when no open card lists it. */
export function startRowHost(questions: readonly StoredQuestion[], item: ItemId): HostName | null {
  for (const question of questions) {
    if (question.kind === "start" && awaitsAnswer(question)) {
      const row = question.rows.find((each) => each.item === item);
      if (row) {
        return row.host;
      }
    }
  }
  return null;
}
