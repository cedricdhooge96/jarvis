import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import { AFTER_RATING_KEY } from "../model/addWork";
import { EMPTY_SETUP } from "../model/settings/setupRows";
import type { Request } from "../protocol/generated/Request";
import type { RepoEntry } from "../protocol/generated/RepoEntry";
import type { FixtureIssue } from "../transport/fixture";
import { atWindow, FIXED_NOW, item, mountApp, PHONE_WINDOW, seeded, unmountAll, type Mounted } from "./test-support";

afterEach(unmountAll);

const CONNECTED: RepoEntry = { state: "confirmed", proposal: null, connectedAt: new Date(FIXED_NOW - 3_600_000).toISOString() };

/** acme/demo's open issues: three assigned to the user, one with the label `export` and the milestone `v2`. */
const DEMO_ISSUES: FixtureIssue[] = [
  { ref: "acme/demo#102", title: "Add CSV export", labels: ["export"], assignee: "me", mine: true, milestone: "v2" },
  { ref: "acme/demo#104", title: "Date format in exports", labels: [], assignee: "me", mine: true },
  { ref: "acme/demo#108", title: "Fix total rounding", labels: ["bug"], assignee: "me", mine: true },
  { ref: "acme/demo#109", title: "Search orders by date", labels: [], assignee: null },
];

/** Two connected repositories, #102 of acme/demo on the board, and acme/demo's open issues. */
const SEED = seeded({
  items: { "acme-demo-102": item({ n: 102, repo: "acme/demo", title: "Add CSV export", class: "todo", worker: null, pr: null }) },
  repos: { "acme/demo": CONNECTED, "acme/api": CONNECTED },
  issues: { "acme/demo": DEMO_ISSUES },
});

const dialog = () => document.querySelector<HTMLDialogElement>("[data-part=add-dialog]")!;

function docsOf<K extends string>(sent: readonly Request[], kind: K) {
  return sent.flatMap((request) => (request.type === "inbox.add" && request.doc.kind === kind ? [request.doc] : []));
}

function issueLists(sent: readonly Request[]) {
  return sent.filter((request): request is Extract<Request, { type: "issues.list" }> => request.type === "issues.list");
}

/** Opens Add work from the header's + Add work, on the tab `tab`. */
async function openAddWork(tab?: "Pick issues" | "Describe") {
  await userEvent.click(await screen.findByTestId("add-work"));
  await waitFor(() => expect(dialog().open).toBe(true));
  if (tab) {
    await userEvent.click(within(dialog()).getByRole("tab", { name: tab }));
  }
}

const linksField = () => within(dialog()).getByRole("textbox", { name: "Links or references, one per line" }) as HTMLTextAreaElement;
const understood = () => within(dialog()).getByRole("list", { name: "Jarvis understood" });

describe("Paste links", () => {
  test("each_add_work_row_has_a_flow_chip_with_choices", async () => {
    const app = mountApp({ fixture: SEED });
    await openAddWork();
    // Board 4.1: the dialog opens on Paste links.
    expect(within(dialog()).getByRole("heading").textContent).toBe("Add work");
    expect(within(dialog()).getByRole("tab", { name: "Paste links" }).getAttribute("aria-selected")).toBe("true");

    await userEvent.fill(linksField(), "https://github.com/acme/demo/issues/102\nacme/api#31");

    // Each row: its number, title, repository, and the flow chip with ▾ (P3's D11 lifted), Feature proposed.
    const rows = within(understood()).getAllByRole("listitem");
    expect(rows).toHaveLength(2);
    const chip = (name: string) => within(understood()).getByRole("combobox", { name }) as HTMLSelectElement;
    expect(chip("Flow for #102").value).toBe("feature");
    expect([...chip("Flow for #31").options].map((option) => option.textContent)).toEqual(["Feature", "Quick fix", "Quick task", "Research", "Brainstorm"]);
    expect(rows[0]!.textContent).toContain("proposed");
    expect(understood().textContent).toContain("▾");
    expect(within(dialog()).getByText("Each Item is rated next. Nothing starts without your Yes.")).toBeTruthy();

    // The user picks Quick fix for #31: the row says it is the user's pick (Ruling R48).
    await userEvent.selectOptions(chip("Flow for #31"), "quick-fix");
    expect(rows[1]!.textContent).not.toContain("proposed");
    expect(within(understood()).getAllByRole("listitem")[1]!.querySelector("[data-part=note]")?.textContent).toBe("your pick");
    await userEvent.click(within(dialog()).getByRole("button", { name: "Add 2" }));

    await waitFor(() => expect(dialog().open).toBe(false));
    // Only a changed chip goes: #102 keeps the engine's proposal and the label rules.
    expect(docsOf(app.transport.sent, "addWork")).toEqual([
      { kind: "addWork", refs: ["acme/demo#102", "acme/api#31"], hold: false, flows: { "acme/api#31": "quick-fix" }, at: new Date(FIXED_NOW).toISOString(), doneAt: null, note: null },
    ]);
    // The fake engine took it: a loose Item of acme/api#31 joins the board, #102 stays the one it was.
    await waitFor(() => expect(screen.getByTestId("hex-acme-api-31")).toBeTruthy());
    expect(app.transport.inbox().find((entry) => entry.kind === "addWork")).toMatchObject({ items: ["acme-demo-102", "acme-api-31"] });
    // The sent links are gone: the next open starts empty.
    await openAddWork();
    expect(linksField().value).toBe("");
  });

  test("a chip the user touched goes, Feature too; an untouched one keeps the proposal (Task 16 M-3)", async () => {
    const app = mountApp({ fixture: SEED });
    await openAddWork();
    await userEvent.fill(linksField(), "acme/demo#102\nacme/api#31");
    await userEvent.selectOptions(within(understood()).getByRole("combobox", { name: "Flow for #102" }), "research");
    await userEvent.selectOptions(within(understood()).getByRole("combobox", { name: "Flow for #102" }), "feature");
    await userEvent.click(within(dialog()).getByRole("button", { name: "Add 2" }));
    await waitFor(() => expect(docsOf(app.transport.sent, "addWork")).toHaveLength(1));
    expect(docsOf(app.transport.sent, "addWork")[0]).toMatchObject({ flows: { "acme/demo#102": "feature" } });
    expect(docsOf(app.transport.sent, "addWork")[0]).not.toHaveProperty(["flows", "acme/api#31"]);
  });

  test("an add with no chip touched carries no flows", async () => {
    const app = mountApp({ fixture: SEED });
    await openAddWork();
    await userEvent.fill(linksField(), "acme/demo#102");
    await userEvent.click(within(dialog()).getByRole("button", { name: "Add 1" }));
    await waitFor(() => expect(docsOf(app.transport.sent, "addWork")).toHaveLength(1));
    expect(docsOf(app.transport.sent, "addWork")[0]).not.toHaveProperty("flows");
  });

  test("a_link_to_an_unconnected_repo_offers_connect", async () => {
    const app = mountApp({ fixture: SEED });
    await openAddWork();
    await userEvent.fill(linksField(), "acme/other#4\nplease add the export");

    const [connect, unread] = within(understood()).getAllByRole("listitem");
    expect(connect!.textContent).toBe("?needs youConnect acme/other?Connect");
    expect(unread!.textContent).toBe("✗not understoodNot an issue link: please add the export");
    // Nothing to add yet: the repository waits for its Connect.
    expect((within(dialog()).getByRole("button", { name: "Add" }) as HTMLButtonElement).disabled).toBe(true);

    await userEvent.click(within(connect!).getByRole("button", { name: "Connect acme/other" }));

    // One button: an empty `repoSetup` doc connects it, as Settings' Set up does; Jarvis reads its Setup.
    await waitFor(() => expect(docsOf(app.transport.sent, "repoSetup")).toHaveLength(1));
    expect(docsOf(app.transport.sent, "repoSetup")[0]).toMatchObject({ repo: "acme/other", rows: EMPTY_SETUP });
    // The engine connects it (`setup_card::doc_taken`, which its tests pin): its entry, unset until its read.
    app.transport.apply({ repos: { "acme/other": { state: "unset", proposal: null, connectedAt: app.transport.now } } });
    await waitFor(() => expect(within(understood()).getByRole("combobox", { name: "Flow for #4" })).toBeTruthy());
    expect(dialog().open).toBe(true);
    await userEvent.click(within(dialog()).getByRole("button", { name: "Add 1" }));
    await waitFor(() => expect(docsOf(app.transport.sent, "addWork")).toHaveLength(1));
    expect(docsOf(app.transport.sent, "addWork")[0]).toMatchObject({ refs: ["acme/other#4"] });
  });
});

test("the lines Add did not send stay in the field, and the dialog stays open", async () => {
  const app = mountApp({ fixture: SEED });
  await openAddWork();
  await userEvent.fill(linksField(), "acme/demo#102\nacme/api#31\nacme/other#4");
  await userEvent.click(within(dialog()).getByRole("button", { name: "Add 2" }));

  await waitFor(() => expect(docsOf(app.transport.sent, "addWork")).toHaveLength(1));
  expect(docsOf(app.transport.sent, "addWork")[0]).toMatchObject({ refs: ["acme/demo#102", "acme/api#31"] });
  await waitFor(() => expect(linksField().value).toBe("acme/other#4"));
  expect(dialog().open).toBe(true);
  expect(within(understood()).getAllByRole("listitem").map((row) => row.textContent)).toEqual(["?needs youConnect acme/other?Connect"]);
});

test("text typed while the Add is on its way stays: only the lines that went are taken out", async () => {
  const app = mountApp({ fixture: SEED });
  await openAddWork();
  await userEvent.fill(linksField(), "acme/demo#102\nacme/other#4");
  const release = app.transport.hold();
  await userEvent.click(within(dialog()).getByRole("button", { name: "Add 1" }));
  await userEvent.type(linksField(), "{End}\nacme/demo#109");
  act(() => release());

  await waitFor(() => expect(docsOf(app.transport.sent, "addWork")).toEqual([expect.objectContaining({ refs: ["acme/demo#102"] })]));
  await waitFor(() => expect(linksField().value).toBe("acme/other#4\nacme/demo#109"));
  expect(dialog().open).toBe(true);
});

describe("Pick issues", () => {
  test("pick_issues_lists_and_ticks_issues", async () => {
    const app = mountApp({ fixture: SEED });
    await openAddWork("Pick issues");

    // The first connected repository, the user's own issues first (board 4.1: Assigned to me is on).
    const repo = within(dialog()).getByRole("combobox", { name: "Repository" }) as HTMLSelectElement;
    expect(repo.value).toBe("acme/demo");
    // Each answer draws the list again: it is read afresh.
    const issues = () => within(dialog()).getByRole("list", { name: "Open issues" });
    await waitFor(() => expect(within(issues()).getAllByRole("checkbox")).toHaveLength(3));
    expect(issueLists(app.transport.sent).at(-1)).toMatchObject({ repo: "acme/demo", search: null, assignedToMe: true, label: null, milestone: null });
    expect(within(issues()).getAllByRole("listitem").map((row) => row.textContent)).toEqual(["#102 Add CSV export", "#104 Date format in exports", "#108 Fix total rounding"]);

    // Assigned to me off: every open issue.
    await userEvent.click(within(dialog()).getByRole("button", { name: /Assigned to me/ }));
    await waitFor(() => expect(within(issues()).getAllByRole("checkbox")).toHaveLength(4));
    expect(issueLists(app.transport.sent).at(-1)).toMatchObject({ assignedToMe: false });

    // A label and the search narrow it, on Find.
    await userEvent.fill(within(dialog()).getByRole("textbox", { name: "Label" }), "export");
    await userEvent.click(within(dialog()).getByRole("button", { name: "Find" }));
    await waitFor(() => expect(within(issues()).getAllByRole("checkbox")).toHaveLength(1));
    expect(issueLists(app.transport.sent).at(-1)).toMatchObject({ label: "export", search: null, milestone: null });
    await userEvent.clear(within(dialog()).getByRole("textbox", { name: "Label" }));
    await userEvent.fill(within(dialog()).getByRole("textbox", { name: "Search" }), "date");
    await userEvent.click(within(dialog()).getByRole("button", { name: "Find" }));
    await waitFor(() => expect(within(issues()).getAllByRole("listitem").map((row) => row.textContent)).toEqual(["#104 Date format in exports", "#109 Search orders by date"]));

    await userEvent.click(within(issues()).getByRole("checkbox", { name: "#104 Date format in exports" }));
    await userEvent.click(within(issues()).getByRole("checkbox", { name: "#109 Search orders by date" }));
    await userEvent.click(within(dialog()).getByRole("button", { name: "Add 2" }));

    await waitFor(() => expect(dialog().open).toBe(false));
    expect(docsOf(app.transport.sent, "addWork")).toEqual([expect.objectContaining({ refs: ["acme/demo#104", "acme/demo#109"], hold: false })]);
  });

  test("a tick goes with a Find, a filter and another tab: a row that does not show is never sent", async () => {
    const app = mountApp({ fixture: SEED });
    await openAddWork("Pick issues");
    const issues = () => within(dialog()).getByRole("list", { name: "Open issues" });
    await waitFor(() => expect(within(issues()).getAllByRole("checkbox")).toHaveLength(3));
    await userEvent.click(within(issues()).getByRole("checkbox", { name: "#102 Add CSV export" }));
    expect(within(dialog()).getByRole("button", { name: "Add 1" })).toBeTruthy();

    // A Find that leaves #102 out of the list: the tick goes with it.
    await userEvent.fill(within(dialog()).getByRole("textbox", { name: "Label" }), "bug");
    await userEvent.click(within(dialog()).getByRole("button", { name: "Find" }));
    await waitFor(() => expect(within(issues()).getAllByRole("listitem").map((row) => row.textContent)).toEqual(["#108 Fix total rounding"]));
    expect((within(dialog()).getByRole("button", { name: "Add" }) as HTMLButtonElement).disabled).toBe(true);

    // A filter: Assigned to me off.
    await userEvent.click(within(issues()).getByRole("checkbox", { name: "#108 Fix total rounding" }));
    await userEvent.click(within(dialog()).getByRole("button", { name: /Assigned to me/ }));
    await waitFor(() => expect((within(dialog()).getByRole("button", { name: "Add" }) as HTMLButtonElement).disabled).toBe(true));

    // Another tab and back: the list is read again, nothing ticked.
    await waitFor(() => expect(within(issues()).getAllByRole("checkbox")).toHaveLength(1));
    await userEvent.click(within(issues()).getByRole("checkbox", { name: "#108 Fix total rounding" }));
    await userEvent.click(within(dialog()).getByRole("tab", { name: "Paste links" }));
    await userEvent.click(within(dialog()).getByRole("tab", { name: "Pick issues" }));
    await waitFor(() => expect(within(issues()).getAllByRole("checkbox")).toHaveLength(3));
    expect(within(issues()).getAllByRole("checkbox").map((box) => (box as HTMLInputElement).checked)).toEqual([false, false, false]);
    expect((within(dialog()).getByRole("button", { name: "Add" }) as HTMLButtonElement).disabled).toBe(true);
    expect(docsOf(app.transport.sent, "addWork")).toEqual([]);
  });

  test("a refused list says why, and a repository with nothing open says so", async () => {
    const app = mountApp({ fixture: SEED });
    await openAddWork("Pick issues");
    await within(dialog()).findByRole("list", { name: "Open issues" });
    app.transport.failNext("invalid");
    await userEvent.selectOptions(within(dialog()).getByRole("combobox", { name: "Repository" }), "acme/api");
    await waitFor(() => expect(within(dialog()).getByText("Issues not listed: injected failure")).toBeTruthy());
    await userEvent.click(within(dialog()).getByRole("button", { name: "Find" }));
    await waitFor(() => expect(within(dialog()).getByText("No open issue matches.")).toBeTruthy());
  });
});

describe("Describe", () => {
  test("describe_sends_a_request_with_hold", async () => {
    const app = mountApp({ fixture: SEED });
    await openAddWork("Describe");
    await userEvent.click(within(dialog()).getByRole("radio", { name: "Hold for my Yes" }));

    const words = within(dialog()).getByRole("textbox", { name: "Describe the work" });
    await userEvent.fill(words, "Add a duration column to the orders export");
    await userEvent.selectOptions(within(dialog()).getByRole("combobox", { name: "Repository" }), "acme/api");
    await userEvent.click(within(dialog()).getByRole("button", { name: "Add" }));

    await waitFor(() => expect(dialog().open).toBe(false));
    // Feature left as it is: no flow, the engine proposes one.
    expect(docsOf(app.transport.sent, "request")).toEqual([
      {
        kind: "request",
        type: "text",
        repo: "acme/api",
        text: "Add a duration column to the orders export",
        attachments: [],
        hold: true,
        at: new Date(FIXED_NOW).toISOString(),
        doneAt: null,
        note: null,
      },
    ]);
    // Jarvis drafts an issue from the words (D12): its card waits in the column.
    await waitFor(() => expect(screen.getByText("New issue in acme/api · draft")).toBeTruthy());
  });

  test("describe_offers_quick_task_research_and_brainstorm", async () => {
    const app = mountApp({ fixture: SEED });
    await openAddWork("Describe");
    // Board 4.1: the flows as one row of choices, Feature first.
    const flow = within(dialog()).getByRole("radiogroup", { name: "Flow" });
    expect(within(flow).getAllByRole("radio").map((radio) => radio.textContent)).toEqual(["Feature ✓", "Quick fix", "Quick task", "Research", "Brainstorm"]);
    expect(within(flow).getByRole("radio", { name: "Feature" }).getAttribute("aria-checked")).toBe("true");
    await userEvent.fill(within(dialog()).getByRole("textbox", { name: "Describe the work" }), "Why do exports time out?");
    await userEvent.click(within(flow).getByRole("radio", { name: "Research" }));
    await userEvent.click(within(dialog()).getByRole("button", { name: "Add" }));
    await waitFor(() => expect(docsOf(app.transport.sent, "request")).toEqual([expect.objectContaining({ text: "Why do exports time out?", flow: "research" })]));
  });

  test("Describe sends Feature when the user picks it (Task 16 M-3)", async () => {
    const app = mountApp({ fixture: SEED });
    await openAddWork("Describe");
    const flow = within(dialog()).getByRole("radiogroup", { name: "Flow" });
    await userEvent.fill(within(dialog()).getByRole("textbox", { name: "Describe the work" }), "Add a total row");
    await userEvent.click(within(flow).getByRole("radio", { name: "Research" }));
    await userEvent.click(within(flow).getByRole("radio", { name: "Feature" }));
    await userEvent.click(within(dialog()).getByRole("button", { name: "Add" }));
    await waitFor(() => expect(docsOf(app.transport.sent, "request")).toEqual([expect.objectContaining({ text: "Add a total row", flow: "feature" })]));
  });

  test("an issue link in the words names its own repository, whatever the select says", async () => {
    const app = mountApp({ fixture: SEED });
    await openAddWork("Describe");
    await userEvent.fill(within(dialog()).getByRole("textbox", { name: "Describe the work" }), "https://github.com/acme/api/issues/31");
    expect((within(dialog()).getByRole("combobox", { name: "Repository" }) as HTMLSelectElement).value).toBe("acme/demo");
    await userEvent.click(within(dialog()).getByRole("button", { name: "Add" }));
    await waitFor(() => expect(docsOf(app.transport.sent, "request")).toEqual([expect.objectContaining({ type: "issue", repo: "acme/api" })]));
  });

  test("sends one request while the write is in flight, and keeps the words when it fails", async () => {
    const app = mountApp({ fixture: SEED });
    await openAddWork("Describe");
    const words = within(dialog()).getByRole("textbox", { name: "Describe the work" }) as HTMLTextAreaElement;
    await userEvent.fill(words, "Add a duration column");
    const release = app.transport.hold();
    const form = dialog().querySelector("form")!;
    fireEvent.submit(form);
    fireEvent.submit(form);
    await waitFor(() => expect((within(dialog()).getByRole("button", { name: "Add" }) as HTMLButtonElement).disabled).toBe(true));
    act(() => release());
    await waitFor(() => expect(dialog().open).toBe(false));
    expect(docsOf(app.transport.sent, "request")).toHaveLength(1);

    await openAddWork("Describe");
    await userEvent.fill(within(dialog()).getByRole("textbox", { name: "Describe the work" }), "Add a total row");
    app.transport.rejectNext(new Error("the engine stopped"));
    await userEvent.click(within(dialog()).getByRole("button", { name: "Add" }));
    expect((await within(dialog()).findByRole("alert")).textContent).toBe("Request not sent: the engine stopped");
    expect((within(dialog()).getByRole("textbox", { name: "Describe the work" }) as HTMLTextAreaElement).value).toBe("Add a total row");
  });
});

describe("Describe's words (the tests of the add dialog it replaced)", () => {
  const words = () => within(dialog()).getByRole("textbox", { name: "Describe the work" }) as HTMLTextAreaElement;

  test("the words are held above the dialog: Cancel keeps them for the next open, and they survive an engine restart", async () => {
    const app = mountApp({ fixture: SEED });
    await openAddWork("Describe");
    await userEvent.fill(words(), "Add a duration column");

    act(() => app.transport.restart());
    act(() => app.transport.apply({ items: { "acme-demo-102": { next: "waits for review" } } }));

    expect(dialog().open).toBe(true);
    expect(words().value).toBe("Add a duration column");
    await userEvent.click(within(dialog()).getByRole("button", { name: "Cancel" }));
    await openAddWork("Describe");
    expect(words().value).toBe("Add a duration column");
  });

  test("Add with no words writes nothing and keeps the dialog open", async () => {
    const app = mountApp({ fixture: SEED });
    await openAddWork("Describe");
    await userEvent.type(words(), "   ");
    await userEvent.click(within(dialog()).getByRole("button", { name: "Add" }));
    expect(docsOf(app.transport.sent, "request")).toEqual([]);
    expect(dialog().open).toBe(true);
  });

  test("after a sent request the focus goes back to the control that opened the dialog, and the words are gone", async () => {
    mountApp({ fixture: SEED });
    const opener = await screen.findByTestId("add-work");
    await openAddWork("Describe");
    await userEvent.fill(words(), "Add a total row");
    await userEvent.click(within(dialog()).getByRole("button", { name: "Add" }));
    await waitFor(() => expect(dialog().open).toBe(false));
    expect(document.activeElement).toBe(opener);
    await openAddWork("Describe");
    expect(words().value).toBe("");
  });
});

describe("the switch", () => {
  test("the_switch_is_remembered", async () => {
    const app = mountApp({ fixture: SEED });
    await openAddWork();
    const group = within(dialog()).getByRole("radiogroup", { name: "After rating" });
    expect(within(group).getByRole("radio", { name: "Start after rating" }).getAttribute("aria-checked")).toBe("true");
    // Board 4.1 (parity M1): one joined control, the chosen segment with its ✓.
    expect(within(group).getAllByRole("radio").map((radio) => radio.textContent)).toEqual(["Start after rating ✓", "Hold for my Yes"]);
    await userEvent.click(within(group).getByRole("radio", { name: "Hold for my Yes" }));
    expect(window.localStorage.getItem(AFTER_RATING_KEY)).toBe("hold");
    await userEvent.fill(linksField(), "acme/demo#104");
    await userEvent.click(within(dialog()).getByRole("button", { name: "Add 1" }));
    await waitFor(() => expect(docsOf(app.transport.sent, "addWork")).toEqual([expect.objectContaining({ hold: true })]));

    // A new page: the switch shows the last choice.
    app.view.unmount();
    mountApp({ fixture: SEED });
    await openAddWork();
    expect(within(dialog()).getByRole("radio", { name: "Hold for my Yes" }).getAttribute("aria-checked")).toBe("true");
  });
});

describe("a remote tab", () => {
  test("a_remote_tab_can_add_work", async () => {
    const app: Mounted = mountApp({ fixture: SEED, role: "remote" });
    await openAddWork();
    await userEvent.fill(linksField(), "acme/demo#109");
    await userEvent.click(within(dialog()).getByRole("button", { name: "Add 1" }));
    await waitFor(() => expect(dialog().open).toBe(false));
    await waitFor(() => expect(app.transport.inbox().find((entry) => entry.kind === "addWork")?.doneAt).not.toBeNull());
    await waitFor(() => expect(screen.getByTestId("hex-acme-demo-109")).toBeTruthy());
  });
});

test("the hive's + ADD opens the same dialog, and the focus goes back to it on close", async () => {
  mountApp({ fixture: SEED });
  const add = await screen.findByTestId("hex-add");
  await userEvent.click(add);
  await waitFor(() => expect(dialog().open).toBe(true));
  expect(within(dialog()).getByRole("heading").textContent).toBe("Add work");
  await userEvent.click(within(dialog()).getByRole("button", { name: "Cancel" }));
  expect([dialog().open, document.activeElement]).toEqual([false, add]);
});

test("on a phone each tab, the switch and the buttons are 44px tall, and nothing leaves the screen", async () => {
  mountApp({ fixture: SEED });
  await atWindow(PHONE_WINDOW, async () => {
    await openAddWork();
    await userEvent.fill(linksField(), "acme/demo#102\nacme/other#4");
    for (const control of within(dialog()).getAllByRole("tab").concat(within(dialog()).getAllByRole("radio"), within(dialog()).getAllByRole("button"))) {
      expect(control.getBoundingClientRect().height, control.textContent ?? "").toBeGreaterThanOrEqual(44);
    }
    expect(dialog().getBoundingClientRect().right).toBeLessThanOrEqual(390);
  });
});
