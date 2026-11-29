import { describe, expect, test } from "vitest";
import { plainHead } from "./windowCard";

describe("the plain-word heads (board 5.13)", () => {
  test("a ceiling card is STRONGER MODEL? and a window card USAGE, by the engine's ids", () => {
    expect(plainHead({ id: "ceiling-acme-demo-15-1", item: "acme-demo-15" })).toBe("STRONGER MODEL?");
    expect(plainHead({ id: "usage-acme-demo-15-2", item: "acme-demo-15" })).toBe("USAGE");
  });

  test("any other Question keeps the head of its kind", () => {
    expect(plainHead({ id: "acme-demo-15-1", item: "acme-demo-15" })).toBeNull();
    expect(plainHead({ id: "run-1", item: null })).toBeNull();
    expect(plainHead({ id: "setup-acme--demo", item: null })).toBeNull();
    expect(plainHead({ id: "ceiling-acme-demo", item: "acme-demo" })).toBeNull();
    // The Item is part of the id: a repository named `usage` is no window card.
    expect(plainHead({ id: "usage-api-15-1", item: "usage-api-15" })).toBeNull();
    expect(plainHead({ id: "usage-usage-api-15-1", item: "usage-api-15" })).toBe("USAGE");
  });
});
