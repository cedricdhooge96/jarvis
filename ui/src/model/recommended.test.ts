import { describe, expect, test } from "vitest";
import { recommendedIndex } from "./recommended";

// Issue #25: one rule finds the recommended option of every card. The engine names an option word for word; a rating
// Question asked before the rater gave an index holds a sentence that may only start with its option.
describe("recommendedIndex", () => {
  const lists = ["List A only", "List B only", "Both"];

  test("finds the option the recommendation is, word for word", () => {
    expect(recommendedIndex(["Keep", "Remove"], "Remove")).toBe(1);
  });

  test("finds the option a stored sentence starts with, in any case", () => {
    expect(recommendedIndex(lists, "List A only, joining each row to its record by id.")).toBe(0);
    expect(recommendedIndex(["30 days", "Until the customer deletes it"], "30 days, as abandoned orders are.")).toBe(0);
    expect(recommendedIndex(["Yes", "No"], "yes: an audit trail outlives the account.")).toBe(0);
  });

  test("takes the longest option the sentence starts with", () => {
    expect(recommendedIndex(["Both", "Both, with a note"], "Both, with a note on each row.")).toBe(1);
  });

  test("an option must end where a word ends in the sentence", () => {
    expect(recommendedIndex(["A", "B"], "Also B, as the parent says.")).toBe(-1);
    expect(recommendedIndex(["UTC", "Local"], "UTCs differ.")).toBe(-1);
  });

  test("is -1 for a sentence that starts with no option, no recommendation, or an empty option", () => {
    expect(recommendedIndex(["Signed-in only", "Guests too"], "Yes: a saved cart lives on the account.")).toBe(-1);
    expect(recommendedIndex(lists, null)).toBe(-1);
    expect(recommendedIndex(lists, undefined)).toBe(-1);
    expect(recommendedIndex(["", "No"], "Anything")).toBe(-1);
    expect(recommendedIndex([], "Yes")).toBe(-1);
  });

  test("a word-for-word option wins over a longer one the text starts with", () => {
    expect(recommendedIndex(["Yes, at once", "Yes"], "Yes")).toBe(1);
  });
});
