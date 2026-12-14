import { screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import type { Request } from "../protocol/generated/Request";
import type { RepoEntry } from "../protocol/generated/RepoEntry";
import type { FixtureIssue, FixtureReviewRequest } from "../transport/fixture";
import { atWindow, FIXED_NOW, mountApp, PHONE_WINDOW, seeded, unmountAll, type Mounted } from "./test-support";

afterEach(unmountAll);

const CONNECTED: RepoEntry = { state: "confirmed", proposal: null, connectedAt: new Date(FIXED_NOW - 3_600_000).toISOString() };

/** acme/demo's epic #40 and its nine sub-issues, and two open issues with the label `bug`. */
const SUB_ISSUES = [41, 42, 43, 44, 45, 46, 47, 48, 49].map((n) => `acme/demo#${n}`);
const DEMO_ISSUES: FixtureIssue[] = [
  { ref: "acme/demo#40", title: "Orders export", labels: ["epic"], assignee: "me", mine: true, subIssues: SUB_ISSUES },
  { ref: "acme/demo#108", title: "Fix total rounding", labels: ["bug"], assignee: "me", mine: true },
  { ref: "acme/demo#110", title: "Fix the date picker", labels: ["bug"], assignee: null },
];

/** The review search's open PRs: six in four repositories, and two drafts that get no row. */
const REVIEW_REQUESTS: FixtureReviewRequest[] = [
  { repo: "acme/api", number: 482, title: "Bump spring-boot from 3.4 to 3.5", author: "dependabot[bot]" },
  { repo: "acme/web-app", number: 415, title: "Bump vite from 7.1 to 7.2", author: "dependabot[bot]" },
  { repo: "acme/api", number: 9, title: "Try the new parser", author: "teammate-a", draft: true },
  { repo: "acme/engine-core", number: 324, title: "Add a timeout to the example runner", author: "teammate-a" },
  { repo: "acme/docs-site", number: 88, title: "Fix two broken links in the setup guide", author: "teammate-b" },
  { repo: "acme/api", number: 497, title: "Validate the import header", author: "teammate-a" },
  { repo: "acme/web-app", number: 7, title: "Sketch the new page", author: "teammate-b", draft: true },
  { repo: "acme/api", number: 501, title: "Retry the export on a timeout", author: "teammate-a" },
];

/** No batch yet, acme/demo connected with its issues, and the board acme/6 at iteration 12. */
const SEED = seeded({
  batch: null,
  repos: { "acme/demo": CONNECTED },
  issues: { "acme/demo": DEMO_ISSUES },
  boards: { "acme/6": { iteration: 12, items: 6, views: { "3": 4 } } },
  reviewRequests: REVIEW_REQUESTS,
});

const dialog = () => document.querySelector<HTMLDialogElement>("[data-part=new-batch-dialog]")!;
const sourceField = () => within(dialog()).getByRole("textbox", { name: /^(Board|Epic|Label or milestone|Board view|Issues)$/ }) as HTMLInputElement;
const nameField = () => within(dialog()).getByRole("textbox", { name: "Name" }) as HTMLInputElement;
const create = () => within(dialog()).getByRole("button", { name: "Create batch" }) as HTMLButtonElement;
const readBack = () => dialog().querySelector<HTMLElement>("[data-part=source-read]")!;

function previews(sent: readonly Request[]) {
  return sent.filter((request): request is Extract<Request, { type: "source.preview" }> => request.type === "source.preview");
}

function newBatchDocs(sent: readonly Request[]) {
  return sent.flatMap((request) => (request.type === "inbox.add" && request.doc.kind === "newBatch" ? [request.doc] : []));
}

async function openNewBatch() {
  await userEvent.click(await screen.findByTestId("new-batch"));
  await waitFor(() => expect(dialog().open).toBe(true));
}

test("the six sources of boards 4.3 and R.1", async () => {
  mountApp({ fixture: SEED });
  await openNewBatch();
  expect(within(dialog()).getByRole("heading").textContent).toBe("New batch");
  const cards = within(dialog()).getByRole("radiogroup", { name: "Source" });
  expect(within(cards).getAllByRole("radio").map((card) => card.textContent)).toEqual([
    "My iterationA board iteration, assigned to me",
    "Epic, start to endEvery sub-issue; the epic closes last",
    "Label or milestoneOpen issues with a label or milestone",
    "Board viewA saved view, with a filter",
    "Hand-pickedA list of issues",
    "PRs that request my reviewOpen PRs that ask you or your teams for a review",
  ]);
  // Board 4.3 opens on the epic: its field asks for one.
  expect(within(cards).getByRole("radio", { checked: true }).textContent).toContain("Epic, start to end");
  expect([sourceField().labels?.[0]?.textContent, sourceField().placeholder]).toEqual(["Epic", "acme/demo#40 or a link"]);

  await userEvent.click(within(cards).getByRole("radio", { name: /^Board view/ }));
  expect(within(cards).getByRole("radio", { checked: true }).textContent).toContain("Board view");
  expect(sourceField().labels?.[0]?.textContent).toBe("Board view");
  // The arrow keys move the pick, as in every radio group.
  await userEvent.keyboard("{ArrowRight}");
  expect(within(cards).getByRole("radio", { checked: true }).textContent).toContain("Hand-picked");
  expect(sourceField().labels?.[0]?.textContent).toBe("Issues");
});

describe("the Reviews source card (board R.1)", () => {
  test("the New batch lists PRs that request my review", async () => {
    const app = mountApp({ fixture: SEED });
    await openNewBatch();
    await userEvent.click(within(dialog()).getByRole("radio", { name: /^PRs that request my review/ }));

    // The search is the user's own requests: no line to type, and Jarvis reads it at once.
    expect(within(dialog()).getAllByRole("textbox").map((field) => field.getAttribute("name"))).toEqual(["name"]);
    // Board R.1: its caption is Read, then the count, its repositories, the first five PRs, the rest and the drafts.
    await waitFor(() => expect(readBack().textContent).toBe("Read6 PRs request your review, in 4 repositories"));
    expect(previews(app.transport.sent)).toEqual([expect.objectContaining({ source: { type: "reviews" } })]);
    const rows = [...dialog().querySelectorAll<HTMLElement>("[data-part=review-request]")];
    expect(rows.map((row) => [...row.children].map((part) => part.textContent))).toEqual([
      ["api #482", "Bump spring-boot from 3.4 to 3.5", "dependabot"],
      ["web-app #415", "Bump vite from 7.1 to 7.2", "dependabot"],
      ["engine-core #324", "Add a timeout to the example runner", "teammate-a"],
      ["docs-site #88", "Fix two broken links in the setup guide", "teammate-b"],
      ["api #497", "Validate the import header", "teammate-a"],
    ]);
    expect(dialog().querySelector("[data-part=reviews-more]")?.textContent).toBe("+ 1 more. 2 draft PRs get no row until they are marked ready.");
    expect(dialog().querySelector("[data-part=reviews-terms]")?.textContent).toBe("GitHub search review-requested:@me. It costs no tokens. Nothing reads a PR before Start.");
    expect(dialog().querySelector("[data-part=reviews-terms] .font-mono")?.textContent).toBe("review-requested:@me");
    expect(nameField().value).toBe("Reviews");

    await userEvent.click(create());
    await waitFor(() => expect(newBatchDocs(app.transport.sent)).toHaveLength(1));
    expect(newBatchDocs(app.transport.sent)[0]).toMatchObject({ source: { type: "reviews" }, name: "Reviews", newItems: "ask" });
  });

  test("the source card is gone while a Reviews batch is open", async () => {
    const fixture = structuredClone(SEED);
    fixture.hud.workspace.batches = {
      b7: { id: "b7", name: "Reviews", mark: "R", source: { type: "reviews" }, iteration: null, state: "open", newItems: "ask", repos: [], beganAt: FIXED_NOW - 60_000 },
    };
    mountApp({ fixture });
    await openNewBatch();

    const cards = within(dialog()).getByRole("radiogroup", { name: "Source" });
    expect(within(cards).getAllByRole("radio")).toHaveLength(5);
    expect(within(cards).queryByRole("radio", { name: /^PRs that request my review/ })).toBeNull();
  });
});

describe("the source's line", () => {
  test("the_understood_line_shows_the_preview", async () => {
    const app = mountApp({ fixture: SEED });
    await openNewBatch();
    await userEvent.fill(sourceField(), "acme/demo#40");
    // Until Jarvis answers, Create waits: a source Jarvis finds nothing behind would be refused silently.
    expect([readBack().textContent, create().disabled]).toEqual(["Jarvis reads the source…", true]);

    await waitFor(() => expect(readBack().textContent).toBe("Understoodepic #40 · 9 sub-issues in acme/demo"));
    expect(previews(app.transport.sent)).toEqual([expect.objectContaining({ source: { type: "epic", ref: "acme/demo#40" } })]);
    expect(create().disabled).toBe(false);

    // Another line: the preview of the old one goes at once, never under the new text.
    await userEvent.fill(sourceField(), "label:bug in acme/demo");
    expect(readBack().textContent).not.toContain("epic #40");
    await waitFor(() => expect(readBack().textContent).toBe("Understoodlabel bug · 2 open issues"));
  });

  test("the preview is asked once the typing stops, and a reply to an older line is dropped", async () => {
    const app = mountApp({ fixture: SEED });
    await openNewBatch();
    await userEvent.type(sourceField(), "acme/demo#40");
    await waitFor(() => expect(readBack().textContent).toBe("Understoodepic #40 · 9 sub-issues in acme/demo"));
    // One request for the whole line, not one per key.
    expect(previews(app.transport.sent)).toHaveLength(1);

    // The reply to #108 lands after the line changed to #40 and before #40 is asked: it never shows under #40.
    const release = app.transport.hold();
    await userEvent.fill(sourceField(), "acme/demo#108");
    await waitFor(() => expect(previews(app.transport.sent)).toHaveLength(2));
    await userEvent.fill(sourceField(), "acme/demo#40");
    release();
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(previews(app.transport.sent)).toHaveLength(2);
    expect(readBack().textContent).toBe("Jarvis reads the source…");
    await waitFor(() => expect(readBack().textContent).toBe("Understoodepic #40 · 9 sub-issues in acme/demo"));
  });

  test("a_bad_source_says_what_it_needs", async () => {
    const app = mountApp({ fixture: SEED });
    await openNewBatch();
    // A line the HUD reads as no source: it says so itself, and asks Jarvis nothing.
    await userEvent.fill(sourceField(), "make it faster");
    expect(readBack().textContent).toBe("Not a source: make it faster. Give an issue, an epic, a board link or a label.");
    expect(create().disabled).toBe(true);
    await userEvent.fill(sourceField(), "acme/demo");
    expect(readBack().textContent).toBe("Not a source: acme/demo. Add the issue number: owner/repo#n.");

    // A line Jarvis reads and finds no source behind: its words.
    await userEvent.fill(sourceField(), "acme/demo#999");
    await waitFor(() => expect(readBack().textContent).toBe("Not a source: acme/demo#999. Give an issue, an epic, a board link or a label."));
    expect(create().disabled).toBe(true);
    expect(newBatchDocs(app.transport.sent)).toEqual([]);
  });

  test("a preview Jarvis cannot answer says why and leaves Create on", async () => {
    const app = mountApp({ fixture: SEED });
    await openNewBatch();
    app.transport.failNext("io");
    await userEvent.fill(sourceField(), "acme/demo#40");
    await waitFor(() => expect(readBack().textContent).toMatch(/^Jarvis could not read the source: /));
    expect(create().disabled).toBe(false);
  });
});

test("the_name_defaults_to_the_source", async () => {
  mountApp({ fixture: SEED });
  await openNewBatch();
  expect(nameField().value).toBe("");
  await userEvent.fill(sourceField(), "acme/demo#40");
  expect(nameField().value).toBe("epic #40");
  await userEvent.fill(sourceField(), "acme/demo#41");
  expect(nameField().value).toBe("epic #41");

  // Once the user names it, the name stays theirs.
  await userEvent.fill(nameField(), "Orders export");
  await userEvent.fill(sourceField(), "label:bug in acme/demo");
  expect(nameField().value).toBe("Orders export");
});

// Issue #12: a view takes every assignee's issues unless Jarvis keeps it to mine.
test("the Board view card keeps a view to my issues unless Only issues assigned to me is off", async () => {
  const app = mountApp({ fixture: SEED });
  await openNewBatch();
  const cards = within(dialog()).getByRole("radiogroup", { name: "Source" });
  const onlyMine = () => within(dialog()).queryByRole("switch", { name: /Only issues assigned to me/ });
  // Only the Board view card has the choice.
  expect(onlyMine()).toBeNull();
  await userEvent.click(within(cards).getByRole("radio", { name: /^Board view/ }));
  expect(onlyMine()?.getAttribute("aria-checked")).toBe("true");
  await userEvent.fill(sourceField(), "acme/6 view 3");
  expect(nameField().value).toBe("view 3 · assigned to me");

  await userEvent.click(onlyMine()!);
  expect([onlyMine()?.getAttribute("aria-checked"), nameField().value]).toEqual(["false", "view 3 · all assignees"]);
  await waitFor(() => expect(readBack().textContent).toContain("Understood"));
  await userEvent.click(create());
  await waitFor(() => expect(newBatchDocs(app.transport.sent)).toHaveLength(1));
  expect(newBatchDocs(app.transport.sent)[0]).toMatchObject({ source: { type: "view", project: "acme/6", view: 3 }, name: "view 3 · all assignees" });

  // The next open has it on again.
  await openNewBatch();
  await userEvent.click(within(within(dialog()).getByRole("radiogroup", { name: "Source" })).getByRole("radio", { name: /^Board view/ }));
  expect(onlyMine()?.getAttribute("aria-checked")).toBe("true");
});

// Issue #35: a batch has no agents at once of its own; the machine's (Settings › Limits and usage) is the one limit.
test("new_batch_asks_no_agents_at_once", async () => {
  mountApp({ fixture: SEED });
  await openNewBatch();
  expect(within(dialog()).queryByRole("spinbutton")).toBeNull();
  expect(within(dialog()).queryByText(/agents at once/i)).toBeNull();
});

test("create_sends_a_new_batch_doc", async () => {
  const app = mountApp({ fixture: SEED });
  await openNewBatch();
  await userEvent.fill(sourceField(), "acme/demo#40");
  await waitFor(() => expect(readBack().textContent).toContain("Understood"));
  await userEvent.click(create());

  await waitFor(() => expect(dialog().open).toBe(false));
  // The board has no row for new Items (Ask or Start): the doc carries its default, Ask.
  expect(newBatchDocs(app.transport.sent)).toEqual([
    {
      kind: "newBatch",
      source: { type: "epic", ref: "acme/demo#40" },
      name: "epic #40",
      newItems: "ask",
      at: new Date(FIXED_NOW).toISOString(),
      doneAt: null,
      note: null,
    },
  ]);
  // The fake engine took it: batch b1 boots, and its chip shows over the hive.
  await waitFor(() => expect(app.transport.inbox().find((entry) => entry.kind === "newBatch")).toMatchObject({ batch: "b1" }));
  await waitFor(() => expect(within(screen.getByRole("radiogroup", { name: "Show" })).getByRole("radio", { name: /epic #40/ })).toBeTruthy());

  // The next open starts empty.
  await openNewBatch();
  expect([sourceField().value, nameField().value]).toEqual(["", ""]);
});

test("an empty name sends none: Jarvis names the batch after its source", async () => {
  const app = mountApp({ fixture: SEED });
  await openNewBatch();
  await userEvent.fill(sourceField(), "acme/demo#40");
  await userEvent.clear(nameField());
  await waitFor(() => expect(create().disabled).toBe(false));
  await userEvent.click(create());
  await waitFor(() => expect(newBatchDocs(app.transport.sent)).toHaveLength(1));
  expect(newBatchDocs(app.transport.sent)[0]).toMatchObject({ name: null });
});

test("a refused create says why in the dialog and keeps what was typed", async () => {
  const app = mountApp({ fixture: SEED });
  await openNewBatch();
  await userEvent.fill(sourceField(), "acme/demo#40");
  await waitFor(() => expect(readBack().textContent).toContain("Understood"));
  app.transport.failNext("invalid");
  await userEvent.click(create());
  await waitFor(() => expect(within(dialog()).getByRole("alert").textContent).not.toBe(""));
  expect([dialog().open, sourceField().value]).toEqual([true, "acme/demo#40"]);
});

test("a_remote_tab_can_create_a_batch", async () => {
  // The engine's gate lets a paired browser send `newBatch` and `source.preview` (a batch is work, spec §5.7).
  const app: Mounted = mountApp({ fixture: SEED, role: "remote" });
  await openNewBatch();
  await userEvent.fill(sourceField(), "acme/demo#40");
  await waitFor(() => expect(readBack().textContent).toContain("Understood"));
  await userEvent.click(create());
  await waitFor(() => expect(dialog().open).toBe(false));
  await waitFor(() => expect(app.transport.inbox().find((entry) => entry.kind === "newBatch")?.doneAt).not.toBeNull());
});

test("Cancel closes the dialog, and the focus goes back to + New batch", async () => {
  mountApp({ fixture: SEED });
  await openNewBatch();
  await userEvent.click(within(dialog()).getByRole("button", { name: "Cancel" }));
  expect([dialog().open, document.activeElement]).toEqual([false, screen.getByTestId("new-batch")]);
});

test("on a phone the cards stay two abreast, each control is 44px tall, and nothing leaves the screen", async () => {
  mountApp({ fixture: SEED });
  await atWindow(PHONE_WINDOW, async () => {
    await openNewBatch();
    const cards = within(dialog()).getAllByRole("radio");
    expect(cards[0]!.getBoundingClientRect().top).toBe(cards[1]!.getBoundingClientRect().top);
    for (const control of [...cards, ...within(dialog()).getAllByRole("button"), sourceField(), nameField()]) {
      expect(control.getBoundingClientRect().height, control.textContent ?? "").toBeGreaterThanOrEqual(44);
    }
    expect(dialog().getBoundingClientRect().right).toBeLessThanOrEqual(390);
  });
});
