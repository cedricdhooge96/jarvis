import { describe, expect, test } from "vitest";
import type { ClassLabels } from "../protocol/generated/ClassLabels";
import { classWords, startTierWords, STEPS, stepAbove, tierWords } from "./tiers";

/** The engine's labels for Claude (`CliAgent::label`), as a snapshot carries them. */
const CLASSES: ClassLabels = { c1: "haiku", c2: "sonnet", c3: "opus", c4: "fable" };

describe("tiers", () => {
  test("a_tier_reads_as_the_providers_model_and_its_effort", () => {
    expect(tierWords("c2/high", CLASSES)).toBe("sonnet, high");
    expect(tierWords("c4/max", CLASSES)).toBe("fable, max");
    expect(classWords("c3", CLASSES)).toBe("opus");
  });

  test("a_class_with_no_label_shows_the_cells_own_words", () => {
    // Before the first snapshot there is no table; a provider may leave a class empty.
    expect(tierWords("c2/high", null)).toBe("c2/high");
    expect(tierWords("c1/medium", { ...CLASSES, c1: "" })).toBe("c1/medium");
    expect(classWords("c4", null)).toBe("c4");
    // A word the HUD does not know as a cell is shown as it came.
    expect(tierWords("opus/medium", CLASSES)).toBe("opus/medium");
  });

  test("an_items_tier_says_the_cell_it_starts_on_and_the_rated_one_when_they_differ", () => {
    // Both cells are the engine's: `item.tier` with the floor and ceiling applied, `rating.tier` as rated (spec §8.5).
    expect(startTierWords("c2/high", "c3/high", CLASSES)).toBe("sonnet, high (rated opus, high)");
    expect(startTierWords("c2/high", "c2/high", CLASSES)).toBe("sonnet, high");
    expect(startTierWords("c2/high", undefined, CLASSES)).toBe("sonnet, high");
    expect(startTierWords(undefined, "c3/high", CLASSES)).toBeNull();
  });

  test("the_ladder_has_six_steps_in_order", () => {
    expect(STEPS).toEqual(["c1/medium", "c2/medium", "c2/high", "c3/medium", "c3/high", "c4/high"]);
  });

  test("a_step_is_above_another_by_its_place_on_the_ladder_not_its_spelling", () => {
    // "c2/high" sorts before "c2/medium" as text; on the ladder it is above it.
    expect(stepAbove("c2/high", "c2/medium")).toBe(true);
    expect(stepAbove("c2/medium", "c2/high")).toBe(false);
    expect(stepAbove("c3/high", "c3/high")).toBe(false);
    expect(stepAbove("c4/high", "c1/medium")).toBe(true);
  });
});
