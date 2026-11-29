import { expect, test } from "vitest";
import { recipe } from "./recipe";

const look = recipe({
  base: "inline-flex border",
  variants: {
    tone: { cyan: "border-accent text-accent", red: "border-danger text-danger" },
    size: { regular: "min-h-11 px-3.5", compact: "min-h-7 px-2" },
  },
  defaults: { tone: "cyan", size: "regular" },
});

test("recipe returns the base and the default of each axis", () => {
  expect(look()).toBe("inline-flex border border-accent text-accent min-h-11 px-3.5");
  expect(look({})).toBe(look());
});

test("recipe swaps one axis's string for the chosen variant", () => {
  expect(look({ tone: "red" })).toBe("inline-flex border border-danger text-danger min-h-11 px-3.5");
  expect(look({ size: "compact" })).toBe("inline-flex border border-accent text-accent min-h-7 px-2");
});

test("recipe output is made only of the strings it was given", () => {
  const TONES = { cyan: "border-accent text-accent", red: "border-danger text-danger" } as const;
  const SIZES = { regular: "min-h-11 px-3.5", compact: "min-h-7 px-2" } as const;
  for (const tone of ["cyan", "red"] as const) {
    for (const size of ["regular", "compact"] as const) {
      // Each axis adds its one whole string, in order: nothing is cut, merged, deduplicated or invented.
      expect(look({ tone, size })).toBe(["inline-flex border", TONES[tone], SIZES[size]].join(" "));
    }
  }
  // An empty axis string adds nothing, not a stray space.
  const bare = recipe({ base: "flex", variants: { tone: { none: "", red: "text-danger" } }, defaults: { tone: "none" } });
  expect(bare()).toBe("flex");
  expect(bare({ tone: "red" })).toBe("flex text-danger");
});
