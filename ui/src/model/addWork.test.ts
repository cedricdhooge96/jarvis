import { describe, expect, test } from "vitest";
import { afterRatingOf, issueRefOf, linesNotSent, refsToAdd, understoodRows } from "./addWork";

const FACTS = {
  repos: ["acme/demo", "acme/api"],
  items: [
    { repo: "acme/demo", n: 102, title: "Add CSV export" },
    { repo: "acme/api", n: 31, title: "Cache the token" },
  ],
};

describe("the link parse", () => {
  test("reads an issue URL and an owner/repo#n reference", () => {
    expect(issueRefOf("https://github.com/acme/demo/issues/102")).toEqual({ repo: "acme/demo", number: 102 });
    expect(issueRefOf("  github.com/acme/demo/issues/7/  ")).toEqual({ repo: "acme/demo", number: 7 });
    expect(issueRefOf("https://github.com/acme/demo/issues/8#issuecomment-1")).toEqual({ repo: "acme/demo", number: 8 });
    expect(issueRefOf("acme/api#31")).toEqual({ repo: "acme/api", number: 31 });
  });

  test("reads no issue from a PR link, a bare number or words", () => {
    for (const text of ["https://github.com/acme/demo/pull/5", "#102", "102", "Add a CSV export", "acme/demo#0", "https://example.com/acme/demo/issues/1"]) {
      expect(issueRefOf(text), text).toBeNull();
    }
  });
});

describe("Jarvis understood", () => {
  test("each line is a row in its order: an issue of a connected repository, one to connect, and a line it cannot read", () => {
    const rows = understoodRows("https://github.com/acme/demo/issues/102\n\nACME/API#31\nacme/other#4\nplease add this\nacme/demo#102", FACTS);
    expect(rows).toEqual([
      { kind: "issue", ref: "acme/demo#102", repo: "acme/demo", number: 102, title: "Add CSV export", why: "proposed" },
      // The connected name, whatever the case typed.
      { kind: "issue", ref: "acme/api#31", repo: "acme/api", number: 31, title: "Cache the token", why: "proposed" },
      { kind: "connect", ref: "acme/other#4", repo: "acme/other", number: 4 },
      { kind: "unread", text: "please add this" },
    ]);
    // Add sends the issues of connected repositories only.
    expect(refsToAdd(rows)).toEqual(["acme/demo#102", "acme/api#31"]);
  });

  test("an issue no Item holds has no title yet", () => {
    expect(understoodRows("acme/demo#140", FACTS)).toEqual([{ kind: "issue", ref: "acme/demo#140", repo: "acme/demo", number: 140, title: null, why: "proposed" }]);
  });
});

test("the switch starts after rating unless the viewer chose to hold", () => {
  expect(afterRatingOf(null)).toBe("start");
  expect(afterRatingOf("hold")).toBe("hold");
  expect(afterRatingOf("other")).toBe("start");
});

describe("as wide as the engine's issue_ref, no wider", () => {
  test("a query or a trailing path is read; a bad repository name, a number past u32, or /ISSUES/ is not", () => {
    expect(issueRefOf("https://github.com/acme/demo/issues/12?q=1")).toEqual({ repo: "acme/demo", number: 12 });
    expect(issueRefOf("https://GitHub.com/acme/demo/issues/12/comments")).toEqual({ repo: "acme/demo", number: 12 });
    expect(issueRefOf("https://github.com/acme/demo/issues/4294967295")).toEqual({ repo: "acme/demo", number: 4294967295 });
    for (const text of ["github.com/acme/../issues/3", "acme/..#3", "./demo#3", "acme/demo#4294967296", "https://github.com/acme/demo/ISSUES/3", "HTTPS://github.com/acme/demo/issues/3"]) {
      expect(issueRefOf(text), text).toBeNull();
    }
    expect(understoodRows("github.com/acme/../issues/3", FACTS)).toEqual([{ kind: "unread", text: "github.com/acme/../issues/3" }]);
  });
});

test("the lines Add did not send stay: a repository to connect and a line that names no issue", () => {
  const sent = ["acme/demo#102", "acme/api#31"];
  expect(linesNotSent("acme/demo#102\n acme/other#4 \n\nhttps://github.com/acme/api/issues/31\nplease add\nACME/DEMO#102", sent, FACTS)).toBe("acme/other#4\nplease add");
  expect(linesNotSent("acme/demo#102", sent, FACTS)).toBe("");
  // An issue typed while the Add was on its way did not go: it stays.
  expect(linesNotSent("acme/demo#102\nacme/demo#140", sent, FACTS)).toBe("acme/demo#140");
});

describe("why a row has its flow (Ruling R48)", () => {
  test("label <name> from a label rule, proposed from the rating or with no Item yet, your pick once the user picked it", () => {
    const facts = {
      repos: ["acme/demo"],
      items: [
        { repo: "acme/demo", n: 1, title: "A", flow: "quick-fix", flowProposed: "label bug" },
        { repo: "acme/demo", n: 2, title: "B", flow: "feature", flowProposed: "not small and clear" },
        { repo: "acme/demo", n: 3, title: "C", flow: "research" },
      ],
    };
    const whys = understoodRows("acme/demo#1\nacme/demo#2\nacme/demo#3\nacme/demo#4", facts).map((row) => (row.kind === "issue" ? row.why : null));
    expect(whys).toEqual(["label bug", "proposed", "your pick", "proposed"]);
  });
});
