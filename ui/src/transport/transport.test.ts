import { describe, expect, test } from "vitest";
import { assetRecordOf, issueListOf, sourcePreviewOf } from "./transport";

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

describe("sourcePreviewOf", () => {
  const base = { understood: "6 PRs request your review", count: 6, repo: null, error: null };

  test("keeps the Reviews preview's repositories, drafts and rows (the Review desk, board R.1)", () => {
    const rows = [{ repo: "acme/api", number: 482, title: "Bump", author: "dependabot[bot]" }];
    expect(sourcePreviewOf({ ...base, repos: 4, drafts: 2, rows })).toEqual({ ...base, repos: 4, drafts: 2, rows });
    // Another source's preview has none of them.
    expect(sourcePreviewOf(base)).toEqual(base);
  });

  test("a malformed row is a malformed preview", () => {
    expect(() => sourcePreviewOf({ ...base, rows: [{ repo: "acme/api", number: "482", title: "Bump", author: "a" }] })).toThrow("malformed");
    expect(() => sourcePreviewOf({ ...base, drafts: "2" })).toThrow("malformed");
  });
});
