import { describe, expect, test } from "vitest";
import type { RequestedReview } from "../protocol/generated/RequestedReview";
import { itemLinks } from "./items";

// The Review desk (board R.8): a review item's `n` is its PR's number, never an issue's.
describe("itemLinks of a review item", () => {
  const requested: RequestedReview = { author: "dependabot[bot]", authorIsBot: true, createdAt: "2026-12-01T09:00:00Z", head: "a".repeat(40), base: "main", draft: false };
  const review = { repo: "acme/api", n: 482, pr: null, links: [], requestedReview: requested };

  test("a review item has no issue link from its number, and links its PR", () => {
    expect(itemLinks(review)).toEqual([{ label: "PR #482", url: "https://github.com/acme/api/pull/482" }]);
  });

  test("a taken-over PR links the issue made for it", () => {
    const taken = { ...review, requestedReview: { ...requested, takenOver: { at: "2026-12-01T10:00:00Z", head: "a".repeat(40), issue: 77 } } };
    expect(itemLinks(taken)).toEqual([
      { label: "Issue #77", url: "https://github.com/acme/api/issues/77" },
      { label: "PR #482", url: "https://github.com/acme/api/pull/482" },
    ]);
  });

  test("an issue Item still links its issue", () => {
    expect(itemLinks({ repo: "acme/demo", n: 101, pr: null, links: [] })).toEqual([{ label: "Issue #101", url: "https://github.com/acme/demo/issues/101" }]);
  });
});
