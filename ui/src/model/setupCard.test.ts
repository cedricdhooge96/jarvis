import { describe, expect, test } from "vitest";
import linesJson from "../../../fixtures/hud-lines.json" with { type: "json" };
import parity from "../../../fixtures/parity.json";
import type { SetupCardRow as WireRow } from "../protocol/generated/SetupCardRow";
import { ASK_WORDS, askKind, asksByItem } from "./ask";
import { cellState } from "./cell";
import { heldReason } from "./held";
import { chipWords, setupCard, setupEditTarget, setupRowWords, testSetupRequest, type SetupCardRow } from "./setupCard";
import type { StoredItem, StoredQuestion } from "./types";

const { questions, items } = parity.hud as unknown as { questions: Record<string, StoredQuestion>; items: Record<string, StoredItem> };

const ID = "setup-acme--api";

/** The parity fixture's setup card of acme/api, with its id. */
const fixtureCard = (): Extract<StoredQuestion, { kind: "choice" }> => ({ ...questions[ID], id: ID }) as Extract<StoredQuestion, { kind: "choice" }>;

/** The card with its wire rows changed: `rows` by name, and its `noTests`. */
function withRows(rows: Partial<Record<WireRow["name"], Partial<WireRow>>>, noTests = false): StoredQuestion {
  const question = fixtureCard();
  const block = question.setup!;
  return {
    ...question,
    setup: { ...block, noTests, rows: block.rows.map((row) => (rows[row.name] ? { ...row, ...rows[row.name] } : row)) },
  };
}

const PARITY_ITEMS = Object.values(items);

/** A row as one line: its label, its value, its tone and its chip's words. */
const line = (row: SetupCardRow) => `${row.label} | ${row.value} | ${row.tone} | ${chipWords(row)}`;

describe("the setup card (boards 3.5 and P1-A)", () => {
  test("a_setup_question_is_a_gold_setup_card", () => {
    const question = fixtureCard();
    // Its own kind, gold beside START? (Decision D1): the card and a closed row wear it.
    expect(askKind(question)).toBe("setup");
    expect(ASK_WORDS.setup).toBe("SETUP?");
    const card = setupCard(question, PARITY_ITEMS)!;
    expect([card.repo, card.head, card.title, card.waiting]).toEqual(["acme/api", "SETUP? · acme/api · 2 Items wait", "How Jarvis works in acme/api", 2]);
    // A card of no Item marks no cell: its Items are HELD · SETUP instead.
    expect(asksByItem([question]).size).toBe(0);
    // Any other choice is no setup card, and an older engine's card with no block stays a plain Question.
    expect(setupCard({ ...questions["clean-up-acme-demo-108"], id: "clean-up-acme-demo-108" } as StoredQuestion, PARITY_ITEMS)).toBeNull();
    const bare: Partial<typeof question> = { ...question };
    delete bare.setup;
    expect(setupCard(bare as StoredQuestion, PARITY_ITEMS)).toBeNull();
    expect(askKind(bare as StoredQuestion)).toBe("question");
  });

  test("rows_follow_board_3_5_and_carry_their_chips", () => {
    const card = setupCard(fixtureCard(), PARITY_ITEMS)!;
    // Board 3.5's rows less D5's three (P1-A's Merge went into the flows in P4); Parts only for a monorepo. No tests:
    // Checks is gold and needs you.
    expect(card.rows.map(line)).toEqual([
      "Install | npm ci | code | Found · lockfile",
      "Checks | none found | attention | Needs you",
      "Dev server | npm run dev · port 3000 | code | Proposed",
      "PR template | .github/pull_request_template.md | path | Found",
      "Reviewers | from CODEOWNERS | code | Found",
      "Board | none: Jarvis moves no card | attention | set this or leave it",
      "Issue creation | draft and confirm | code | Default",
      "Permissions | safe auto · 0 commands always allowed | code | Default",
      "Flow | Feature | code | Default",
    ]);
    expect(card.rows.map((row) => row.chip)).toEqual(["found", "needs you", "proposed", "found", "found", "set this or leave it", "default", "default", "default"]);
    // User-flow P4 (board 3.5): Issue creation and Flow open the Flows tab, Permissions its tab.
    // Ruling R49: one short word shown, the full words its name.
    expect(card.rows.flatMap((row) => (row.link === undefined ? [] : [[row.label, row.link.tab, row.link.words, row.link.name]]))).toEqual([
      ["Issue creation", "flows", "Change", "Change in Flows"],
      ["Permissions", "permissions", "Change", "Change in Permissions"],
      ["Flow", "flows", "Open", "Open the flow builder"],
    ]);
    expect(card.noTests).toBe(true);
    expect(card.evidence).toBe("found in .github/pull_request_template.md, CODEOWNERS, package-lock.json; no tests found");
  });

  test("a monorepo's parts, a board and a row board 3.5 does not draw show when Jarvis or the user set them", () => {
    const card = setupCard(
      withRows({
        checks: { value: ["npm run lint", "npm test"], source: "found", file: ".github/workflows/ci.yml" },
        parts: {
          value: [
            { path: "apps/web", checks: ["npm test --workspace web"], devServer: { command: "npm run dev --workspace web", port: 5173, workerPorts: 5183 } },
            { path: "packages/ui", checks: [], devServer: null },
          ],
          source: "proposed",
        },
        board: { value: { words: { done: "Done", progress: "In Progress", review: "In Review", hold: "On Hold" }, fields: ["Size"] }, source: "setHere" },
        reviewers: { value: { kind: "logins", logins: ["reviewer-a", "reviewer-b"] }, source: "setHere" },
        filesToCopy: { value: [".env.local"], source: "setHere" },
        permissionMode: { value: "safeAuto", source: "default" },
      }),
      PARITY_ITEMS,
    )!;
    expect(card.rows.map(line)).toEqual([
      "Install | npm ci | code | Found · lockfile",
      "Checks | npm run lint · npm test | code | Found · CI file",
      "Parts | apps/web (dev :5173), packages/ui | code | Proposed",
      "Dev server | npm run dev · port 3000 | code | Proposed",
      "PR template | .github/pull_request_template.md | path | Found",
      "Reviewers | reviewer-a, reviewer-b | code | Set here",
      "Board | In Progress · In Review · Done · On Hold · fields Size | code | Set here",
      // A row the board does not draw shows only when it is not the default: a guess or a value the user set.
      "Files to copy | .env.local | path | Set here",
      "Issue creation | draft and confirm | code | Default",
      "Permissions | safe auto · 0 commands always allowed | code | Default",
      "Flow | Feature | code | Default",
    ]);
  });

  test("a failed read shows the defaults, each row set this or leave it, and its line as the evidence", () => {
    const empty = Object.fromEntries(fixtureCard().setup!.rows.map((row) => [row.name, { source: "empty" as const, file: undefined }]));
    const question = withRows({ ...empty, install: { value: null, source: "empty" }, devServer: { value: null, source: "empty" }, prTemplate: { value: null, source: "empty" } });
    const card = setupCard({ ...question, evidence: "could not read the setup of acme/api: the host is down" } as StoredQuestion, PARITY_ITEMS)!;
    expect(card.rows.map(line)).toEqual([
      "Install | none | none | set this or leave it",
      "Checks | none | none | set this or leave it",
      "Dev server | none | none | set this or leave it",
      "PR template | none | none | set this or leave it",
      "Reviewers | from CODEOWNERS | code | set this or leave it",
      "Board | none: Jarvis moves no card | attention | set this or leave it",
      "Issue creation | draft and confirm | code | Default",
      "Permissions | safe auto · 0 commands always allowed | code | set this or leave it",
      "Flow | Feature | code | Default",
    ]);
    expect(card.evidence).toBe("could not read the setup of acme/api: the host is down");
  });

  test("a dev server's start timeout shows when it is not the default 30 s (issue #9)", () => {
    const server = { command: "mvn quarkus:dev", port: 8280, workerPorts: 8290 };
    expect(setupRowWords("devServer", { ...server, startTimeoutSecs: 30 })).toBe("mvn quarkus:dev · port 8280");
    expect(setupRowWords("devServer", server)).toBe("mvn quarkus:dev · port 8280");
    expect(setupRowWords("devServer", { ...server, startTimeoutSecs: 120 })).toBe("mvn quarkus:dev · port 8280 · waits 120 s");
  });

  test("a value of a shape the HUD does not know shows nothing", () => {
    const card = setupCard(withRows({ devServer: { value: { cmd: 3 }, source: "proposed" }, reviewers: { value: { kind: "team" }, source: "found" } }), PARITY_ITEMS)!;
    expect(card.rows.filter((row) => ["Dev server", "Reviewers"].includes(row.label)).map(line)).toEqual(["Dev server |  | none | Proposed", "Reviewers |  | none | Found · CODEOWNERS"]);
  });

  test("a found chip names what the file is, as board 3.5 does", () => {
    const found = (file: string, value = "npm test") => chipWords({ chip: "found", file, value });
    expect([found("package-lock.json"), found("pnpm-lock.yaml"), found("yarn.lock"), found("bun.lockb"), found("Cargo.lock")]).toEqual(Array(5).fill("Found · lockfile"));
    expect([found(".github/workflows/ci.yml"), found(".gitlab-ci.yml")]).toEqual(["Found · CI file", "Found · CI file"]);
    expect([found("package.json"), found("Makefile"), found("blocks.json")]).toEqual(["Found · package.json", "Found · Makefile", "Found · blocks.json"]);
    expect(found(".github/pull_request_template.md", ".github/pull_request_template.md")).toBe("Found");
  });

  test("Issue creation reads Feature's step 1 as the layers give it", () => {
    const at = "2026-10-30T09:00:00.000Z";
    const flows = { id: "1-flows", kind: "flows", repo: "acme/api", at, doneAt: at, note: null, layer: { shared: null, flows: { feature: { name: null, kind: null, own: null, steps: { issue: { on: null, decides: null, model: null, instructions: null, prompt: null, runWhen: null, ifFails: null, options: { kind: "issue", creation: "createAtOnce" } } } } }, labelRules: null, deleted: [] } };
    const card = setupCard(fixtureCard(), PARITY_ITEMS, [flows as never])!;
    expect(card.rows.find((row) => row.label === "Issue creation")).toMatchObject({ value: "create at once", chip: "set here" });
  });

  test("one Item waits in the singular, none says nothing", () => {
    const one = PARITY_ITEMS.filter((item) => !(item.repo === "acme/api" && item.n === 36));
    expect(setupCard(fixtureCard(), one)!.head).toBe("SETUP? · acme/api · 1 Item waits");
    expect(setupCard(fixtureCard(), [])!.head).toBe("SETUP? · acme/api");
  });

  test("Edit's place and the test setup's request", () => {
    expect(setupEditTarget("acme/api")).toEqual({ section: "repositories", repo: "acme/api", tab: "setup" });
    expect(testSetupRequest("acme/api")).toBe("Add a test setup to acme/api: a test runner, one test, and a check command.");
  });
});

describe("HELD · SETUP (board P1-A)", () => {
  test("an_item_waiting_for_its_setup_is_held_setup", () => {
    const item = { ...items["acme-api-35"]!, waits: "setup" as const };
    expect(item.next).toBe(linesJson.waitsForTheSetup);
    // Ruling R43: the engine's hold, not the line.
    const held = heldReason(item, new Set());
    expect(held).toBe("SETUP");
    expect(cellState(item, { asks: [], hostDown: false, held, paused: false, startInFlight: false, ratingInFlight: false, sessionIdle: false, relaying: false })).toEqual({ word: "HELD", sub: "SETUP", badge: null });
    // A parked Item's old line holds nothing, and a line that only starts like it is not the hold.
    expect(heldReason(item, new Set([item.id]))).toBeNull();
    expect(heldReason({ id: item.id }, new Set())).toBeNull();
  });

  // Bounded resources, fix round 1 (I1): while the setup read waits for a model place, the engine holds its Items for
  // that place; their line stays the setup's, and the cell says what holds them now.
  test("an_item_whose_setup_read_waits_for_a_model_place_is_held_model_place", () => {
    const item = { ...items["acme-api-35"]!, waits: "callPlace" as const };
    expect(item.next).toBe(linesJson.waitsForTheSetup);
    const held = heldReason(item, new Set());
    expect(held).toBe("MODEL PLACE");
    expect(cellState(item, { asks: [], hostDown: false, held, paused: false, startInFlight: false, ratingInFlight: false, sessionIdle: false, relaying: false })).toEqual({ word: "HELD", sub: "MODEL PLACE", badge: null });
    // The setup card still counts it: it counts by the line, which is the setup's.
    expect(setupCard(fixtureCard(), [item, items["acme-api-36"]!])!.waiting).toBe(2);
  });
});
