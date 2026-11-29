import { describe, expect, test } from "vitest";
import { assetRecordOf, issueListOf } from "./transport";

describe("assetRecordOf", () => {
  test("reads the engine's asset record from an asset.put reply", () => {
    const record = { id: "a".repeat(32), name: "shot.png", contentType: "image/png", sizeBytes: 9 };
    expect(assetRecordOf({ ...record, extra: true })).toEqual(record);
  });

  test("refuses a result that is not an asset record", () => {
    for (const result of [undefined, null, "shot.png", { id: "a", name: "shot.png", contentType: "image/png" }, { id: 1, name: "x", contentType: "y", sizeBytes: 1 }]) {
      expect(() => assetRecordOf(result)).toThrow("the engine's asset record is malformed");
    }
  });
});

describe("issueListOf", () => {
  test("reads the issues and whether more matched, leaving out a row that is no issue", () => {
    const row = { ref: "acme/demo#102", title: "Add CSV export", labels: ["export"], assignee: null };
    expect(issueListOf({ issues: [row, { ref: 5 }], more: true })).toEqual({ issues: [row], more: true });
  });

  test("refuses a result that is not an issue list", () => {
    for (const result of [undefined, null, [], { issues: [] }, { issues: "none", more: false }]) {
      expect(() => issueListOf(result)).toThrow("the engine's issue list is malformed");
    }
  });
});
