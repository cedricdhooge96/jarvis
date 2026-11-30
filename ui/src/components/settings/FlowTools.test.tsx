import { waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../../index.css";
import type { FlowLayer } from "../../protocol/generated/FlowLayer";
import { emptyFlowPatch, emptyLayer, emptyPatch } from "../../model/flowLayers";
import { cleanUp, flowsDoc, flowsDocsSent, IMPLEMENT_SET_HERE, openFlows, SET_HERE, SITE } from "./flows-test-support";
import { flowCase } from "../../transport/fixtureViews";
import {
  COMPARE_RETRY_QA_OFF,
  EXPORT_NO_FLOWS,
  EXPORT_QA_OFF,
  EXPORT_QA_ON,
  HISTORY_PROMPTED_THEN_RETRY,
  HISTORY_QA_OFF_THEN_RETRY,
  IMPORT_ALLOW_LIST_REFUSED,
  IMPORT_AUDIT,
  IMPORT_KEEPS_PROMPTS,
  IMPORT_LEFT_OUT,
  PREVIEW_AUDIT_ON_102,
  PREVIEW_CLAIM_ASKS_102,
  RESTORE_PROMPTED,
  RESTORE_QA_OFF,
  SAVED_PR_57,
} from "./flow-replies";

/*
 * The flow builder's tools row (board 3.6) and its pages: Preview on an issue (board 3.7, D22), Compare with default
 * and History (D23: board 3.7's panel with board 3.8's lines), Export and Import (D23, board 3.8). Each reads with a
 * request and commits nothing; Restore and Import stage a whole layer that waits for Apply.
 */

afterEach(cleanUp);

const section = () => document.querySelector<HTMLElement>("[data-part=repositories]")!;
const flowsPage = () => section().querySelector<HTMLElement>("[data-repo-page=flows]")!;
const tools = () => flowsPage().querySelector<HTMLElement>("[data-part=flow-tools]")!;
const tool = () => flowsPage().querySelector<HTMLElement>("[data-part=flow-tool]")!;

const bar = () => document.querySelector<HTMLElement>("[data-part=apply-bar]");
const apply = () => userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);
const open = (name: string) => userEvent.click(within(tools()).getByRole("button", { name }));
const linesOf = (list: HTMLElement) => [...list.querySelectorAll("li")].map((line) => `${line.dataset["mark"]} ${line.lastElementChild!.lastChild!.textContent}`);

const ISSUES = { "acme/site": [{ ref: "acme/site#102", title: "Add CSV export", labels: [], assignee: null }] };
const QA_OFF: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { qa: { ...emptyPatch(), on: false } } } } };
const RETRY: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { qa: { ...emptyPatch(), on: false }, checks: { ...emptyPatch(), ifFails: "retry" } } } } };
/** Feature with an own command step after Implement (7a). */
const AUDIT: FlowLayer = {
  ...emptyLayer(),
  flows: {
    feature: {
      ...emptyFlowPatch(),
      own: [{ id: "o1", point: "afterImplement", kind: { kind: "command", command: "pnpm audit --prod" }, name: "Audit", settings: { on: true, decides: "automatic", model: null, instructions: null, prompt: null, runWhen: { kind: "always" }, ifFails: "stop", options: { kind: "none" } } }],
    },
  },
};
const FIRST_AT = "2026-11-18T09:30:00.000Z";
const SECOND_AT = "2026-11-18T10:30:00.000Z";

test("the tools row is board 3.6's: Preview on an issue, Compare with default, History, Import, Export, and the repository file", async () => {
  await openFlows();
  expect(within(tools()).getAllByRole("button").map((button) => button.textContent)).toEqual(["Preview on an issue", "Compare with default", "History", "Import", "Export", "Save to the repository"]);
  expect(tools().querySelector("[data-part=repo-file]")?.textContent).toBe("Repository file: none");
});

test("the_preview_shows_will_run_will_ask_and_skipped_with_reasons", async () => {
  const app = await openFlows({ issues: ISSUES, inbox: [flowsDoc(AUDIT)] });
  app.transport.setReply("flow.preview", { ok: true, result: PREVIEW_AUDIT_ON_102 });
  await open("Preview on an issue");
  await userEvent.type(within(tool()).getByRole("textbox", { name: "Issue" }), "#102");
  await userEvent.click(within(tool()).getByRole("button", { name: "Preview" }));

  const rows = await waitFor(() => within(tool()).getByRole("list", { name: "Feature on #102" }));
  // Board 3.7: "Preview · nothing runs", the flow, the issue's title.
  expect(tool().querySelector("[data-part=preview-head]")?.textContent).toBe("Preview · nothing runsflow: Feature");
  expect(within(tool()).getByRole("heading", { level: 3 }).textContent).toBe("#102 Add CSV export");
  const row = (number: string) => [...rows.querySelectorAll<HTMLElement>("li")].find((each) => each.querySelector("[data-part=number]")?.textContent === number)!;
  const shown = (number: string) => [row(number).querySelector("[data-part=verdict]")?.textContent, row(number).querySelector("[data-part=why]")?.textContent ?? ""];
  expect(shown("1")).toEqual(["Will run", ""]);
  expect(shown("3")).toEqual(["Will ask you", "you start it"]);
  expect(shown("10")).toEqual(["Skipped", "no dev server"]);
  // D22: no rating yet, so the plan's rule depends on it.
  expect(shown("5")).toEqual(["Depends", "depends on the rating: runs when the rating asks for a plan"]);
  expect(shown("13")).toEqual(["Will ask you", "your Yes"]);
  // Board 3.7: an own step reads "Yours · <its name>".
  expect(row("7a").querySelector("[data-part=name]")?.textContent).toBe("Yours · Audit");
  // The preview reads: it commits nothing.
  expect(app.transport.sent.filter((request) => request.type === "flow.preview").map((request) => request.type === "flow.preview" && [request.repo, request.flow, request.ref])).toEqual([["acme/site", "feature", "#102"]]);
  expect(flowsDocsSent(app)).toHaveLength(0);
});

test("the_preview_counts_the_moments_that_need_you", async () => {
  const claimAsks: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { claim: { ...emptyPatch(), decides: "askMe" } } } } };
  const app = await openFlows({ issues: ISSUES, inbox: [flowsDoc(claimAsks)] });
  app.transport.setReply("flow.preview", { ok: true, result: PREVIEW_CLAIM_ASKS_102 });
  await open("Preview on an issue");
  await userEvent.type(within(tool()).getByRole("textbox", { name: "Issue" }), "acme/site#102");
  await userEvent.click(within(tool()).getByRole("button", { name: "Preview" }));

  await waitFor(() => expect(tool().querySelector("[data-part=needs-you]")?.textContent).toBe("3 moments need you: Start, Claim on the board, Merge."));
  // Gold: the user acts (board 0.1).
  expect(getComputedStyle(tool().querySelector<HTMLElement>("[data-part=needs-you]")!).color).toBe("rgb(242, 184, 75)");
});

test("the preview says why it could not read: an issue the repository does not have", async () => {
  const app = await openFlows({ issues: ISSUES });
  app.transport.setReply("flow.preview", { ok: false, error: { code: "not_found", message: "no issue acme/site#999" } });
  await open("Preview on an issue");
  await userEvent.type(within(tool()).getByRole("textbox", { name: "Issue" }), "#999");
  await userEvent.click(within(tool()).getByRole("button", { name: "Preview" }));
  await waitFor(() => expect(tool().querySelector("[data-part=tool-failed]")?.textContent).toBe("Not read: no issue acme/site#999"));
});

test("compare_lists_each_change_from_default", async () => {
  const app = await openFlows({ inbox: [flowsDoc(RETRY)] });
  app.transport.setReply("flows.compare", { ok: true, result: COMPARE_RETRY_QA_OFF });
  await open("Compare with default");

  const list = await waitFor(() => within(tool()).getByRole("list", { name: "2 differences from the default" }));
  expect(linesOf(list)).toEqual(["changed Checks: if it fails stop → retry", "changed Manual QA: off"]);
  expect(tool().querySelector("[data-part=tool-head]")?.textContent).toBe("Compare with default · flow: Feature");
});

test("history_restores_a_version_as_a_staged_change: the engine's diff from now before the Yes, then the restores mark (Ruling R9)", async () => {
  const PROMPTED: FlowLayer = { ...emptyLayer(), flows: { feature: { ...emptyFlowPatch(), steps: { qa: { ...emptyPatch(), on: false }, implement: { ...emptyPatch(), prompt: "The old way." } } } } };
  const app = await openFlows({ inbox: [flowsDoc(PROMPTED, FIRST_AT), flowsDoc(RETRY, SECOND_AT)] });
  app.transport.setReply("flows.history", { ok: true, result: HISTORY_PROMPTED_THEN_RETRY });
  app.transport.setReply("flows.restore", { ok: true, result: RESTORE_PROMPTED });
  await open("History");

  const versions = await waitFor(() => {
    const listed = [...tool().querySelectorAll<HTMLElement>("[data-part=version]")];
    expect(listed).toHaveLength(2);
    return listed;
  });
  // Newest first, each with board 3.8's lines; the newest is the flows now, with no Restore.
  expect(linesOf(within(versions[0]!).getByRole("list"))).toEqual(["changed Implement, tests first: full prompt back to the default", "changed Checks: if it fails stop → retry"]);
  expect(within(versions[0]!).queryByRole("button", { name: /Restore/ })).toBeNull();
  expect(versions[0]!.querySelector("[data-part=version-now]")?.textContent).toBe("Now");

  // Restore asks the engine what would change from now, and shows it before anything is staged.
  await userEvent.click(within(versions[1]!).getByRole("button", { name: "Restore this version" }));
  const restored = await waitFor(() => within(versions[1]!).getByRole("list", { name: "2 differences from now" }));
  // Board 3.8's evidence line over the lines, so it is plain which list Stage the restore takes.
  expect(versions[1]!.querySelector("[data-part=restore-caption]")?.textContent).toBe("Restore · 2 differences from now");
  expect(versions[1]!.querySelector("[data-part=restore-caption]")!.compareDocumentPosition(restored) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(linesOf(restored)).toEqual(["changed Implement, tests first: full prompt set", "changed Checks: if it fails retry → stop"]);
  expect([...within(versions[1]!).getByRole("list", { name: "1 changed text would run" }).querySelectorAll("li")].map((line) => line.textContent)).toEqual(["prompt of Implement, tests first"]);
  const asked = app.transport.sent.filter((request) => request.type === "flows.restore");
  expect(asked.map((request) => request.type === "flows.restore" && [request.repo, request.version])).toEqual([["acme/site", `${Date.parse(FIRST_AT)}-flows-site`]]);
  expect(bar()).toBeNull();

  await userEvent.click(within(versions[1]!).getByRole("button", { name: "Stage the restore" }));
  // Staged, not sent: the Apply bar names it.
  await waitFor(() => expect(bar()?.textContent).toMatch(/Flows: every flow and label rule/));
  expect(bar()?.textContent).toMatch(/the version of/);
  expect(flowsDocsSent(app)).toHaveLength(0);
  expect(tool().querySelector("[data-part=restore-staged]")).toBeTruthy();
  // Discarded, the note goes with it: it reads the draft.
  await userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=discard-settings]")!);
  await waitFor(() => expect(tool().querySelector("[data-part=restore-staged]")).toBeNull());
  await userEvent.click(within(versions[1]!).getByRole("button", { name: "Stage the restore" }));

  const promptReads = () => app.transport.sent.filter((request) => request.type === "prompt.get").length;
  const readsBefore = promptReads();
  // The engine's views with the restored version taken (`fixtures/flow-views.json`).
  app.transport.showOnTake(flowCase("FlowTools: history_restores_a_version_as_a_staged_change: the engine's diff from now before the Yes, then the restores mark (Ruling R9) (2)"));
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  const doc = flowsDocsSent(app)[0]!;
  expect(doc.restores).toBe(`${Date.parse(FIRST_AT)}-flows-site`);
  // The engine builds the restored layer, prompts included: the HUD reads no prompt back for it.
  expect(promptReads()).toBe(readsBefore);
  // The engine takes the version's whole layer (`tests/serve.rs`' the_flow_requests_answer_and_a_restore_takes_the_whole_version).
  await waitFor(() => expect(bar()?.textContent ?? "").toMatch(/applied/));
  expect(tool().querySelector("[data-part=restore-staged]")).toBeNull();
});

test("a restore goes alone: a value staged beside it holds the Apply (the engine takes the version's whole layer)", async () => {
  const app = await openFlows({ inbox: [flowsDoc(QA_OFF, FIRST_AT), flowsDoc(RETRY, SECOND_AT)] });
  app.transport.setReply("flows.history", { ok: true, result: HISTORY_QA_OFF_THEN_RETRY });
  app.transport.setReply("flows.restore", { ok: true, result: RESTORE_QA_OFF });
  // A switch staged first: Stage the restore says at once that a restore goes alone.
  await userEvent.click(within(flowsPage()).getByRole("switch", { name: "Step 10 Manual QA" }));
  await open("History");
  const again = await waitFor(() => {
    const listed = [...tool().querySelectorAll<HTMLElement>("[data-part=version]")];
    expect(listed).toHaveLength(2);
    return listed;
  });
  await userEvent.click(within(again[1]!).getByRole("button", { name: "Restore this version" }));
  await within(again[1]!).findByRole("button", { name: "Stage the restore" });
  expect(again[1]!.querySelector("[data-part=restore-alone]")?.textContent).toBe("A restore goes alone: discard the other flow changes of this repository first, or Apply stops.");
  await userEvent.click(within(again[1]!).getByRole("button", { name: "Stage the restore" }));
  await waitFor(() => expect(bar()?.textContent).toMatch(/the version of/));
  await apply();
  await waitFor(() => expect(bar()?.textContent).toMatch(/A restore goes alone: discard the other flow changes of this repository, or the restore/));
  expect(flowsDocsSent(app)).toHaveLength(0);
});

test("a restore the engine cannot answer says why, and stages nothing", async () => {
  const app = await openFlows({ inbox: [flowsDoc(QA_OFF, FIRST_AT), flowsDoc(RETRY, SECOND_AT)] });
  app.transport.setReply("flows.history", { ok: true, result: HISTORY_QA_OFF_THEN_RETRY });
  await open("History");
  const versions = await waitFor(() => {
    const listed = [...tool().querySelectorAll<HTMLElement>("[data-part=version]")];
    expect(listed).toHaveLength(2);
    return listed;
  });
  app.transport.failNext("not_found");
  await userEvent.click(within(versions[1]!).getByRole("button", { name: "Restore this version" }));
  await waitFor(() => expect(versions[1]!.querySelector("[data-part=tool-failed]")?.textContent).toMatch(/^Not read: /));
  expect(within(versions[1]!).queryByRole("button", { name: "Stage the restore" })).toBeNull();
  expect(bar()).toBeNull();
});

test("export_gives_the_file_text", async () => {
  const app = await openFlows({ inbox: [flowsDoc(QA_OFF)] });
  app.transport.setReply("flows.export", { ok: true, result: EXPORT_QA_OFF });
  await open("Export");

  const text = '{\n  "jarvis": 1,\n  "flows": {\n    "feature": {\n      "steps": {\n        "qa": {\n          "on": false\n        }\n      }\n    }\n  }\n}\n';
  await waitFor(() => expect(tool().querySelector("[data-part=export-text]")?.textContent).toContain('"jarvis": 1'));
  expect(tool().querySelector("[data-part=export-text]")?.textContent).toBe(text);
  expect(within(tool()).getByRole("button", { name: "Copy" })).toBeTruthy();
  const save = within(tool()).getByRole("link", { name: "Save" });
  expect(save.getAttribute("download")).toBe("flows.json");
  // The shell saves only the HUD's own files: a blob: URL, never a data: URL (shell/src/download.rs).
  expect(save.getAttribute("href")).toMatch(/^blob:/);
  expect(await (await fetch(save.getAttribute("href")!)).text()).toBe(text);
});

const FILE = JSON.stringify(
  {
    jarvis: 1,
    flows: {
      feature: {
        own: [{ id: "o1", point: "afterImplement", kind: { kind: "command", command: "pnpm audit --prod" }, name: "Audit", settings: { on: true, decides: "automatic", runWhen: { kind: "always" }, ifFails: "stop", options: { kind: "none" } } }],
      },
    },
  },
  null,
  2,
);

test("import_shows_the_diff_before_apply: the engine reads the file and answers its changes, before the Yes (Ruling R9)", async () => {
  const app = await openFlows();
  app.transport.setReply("flows.import", { ok: true, result: IMPORT_ALLOW_LIST_REFUSED }, { text: '{\n  "jarvis": 1,\n  "allowList": []\n}' });
  app.transport.setReply("flows.import", { ok: true, result: IMPORT_AUDIT }, { text: FILE });
  await open("Import");
  const field = within(tool()).getByRole("textbox", { name: "The flow file" });

  // A file that does not read: the engine names its line, and nothing is staged.
  await userEvent.fill(field, '{\n  "jarvis": 1,\n  "allowList": []\n}');
  await userEvent.click(within(tool()).getByRole("button", { name: "Read the file" }));
  await waitFor(() => expect(tool().querySelector("[data-part=import-refused]")?.textContent).toBe('Line 3: "allowList": a flow file holds no permission or allow list'));
  expect(within(tool()).queryByRole("button", { name: "Stage the import" })).toBeNull();

  await userEvent.fill(field, FILE);
  await userEvent.click(within(tool()).getByRole("button", { name: "Read the file" }));
  // Board 3.8: the engine's differences, then each new command in mono, before anything is staged.
  const lines = await waitFor(() => within(tool()).getByRole("list", { name: "1 difference from your flow" }));
  expect(linesOf(lines)).toEqual(["added Command · pnpm audit --prod after Implement"]);
  expect([...within(tool()).getByRole("list", { name: "1 new command would run" }).querySelectorAll("li")].map((line) => line.textContent)).toEqual(["pnpm audit --prod"]);
  expect(app.transport.sent.filter((request) => request.type === "flows.import").map((request) => request.type === "flows.import" && [request.repo, request.text])).toEqual([
    ["acme/site", '{\n  "jarvis": 1,\n  "allowList": []\n}'],
    ["acme/site", FILE],
  ]);
  expect(bar()).toBeNull();

  await userEvent.click(within(tool()).getByRole("button", { name: "Stage the import" }));
  await waitFor(() => expect(bar()?.textContent).toMatch(/the imported flow file/));
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  const doc = flowsDocsSent(app)[0]!;
  expect(doc.imported).toBe(true);
  expect(doc.layer.flows["feature"]?.own?.map((own) => own.kind)).toEqual([{ kind: "command", command: "pnpm audit --prod" }]);
});

test("an import names each flow the engine left out, and keeps the local flow (Rulings R32, R36)", async () => {
  const DOCS_ONLY: FlowLayer = { ...emptyLayer(), flows: { fdocs: { ...emptyFlowPatch(), name: "Docs only", kind: "code" } } };
  const app = await openFlows({ inbox: [flowsDoc(DOCS_ONLY)] });
  app.transport.setReply("flows.import", { ok: true, result: IMPORT_LEFT_OUT });
  await open("Import");
  await userEvent.fill(within(tool()).getByRole("textbox", { name: "The flow file" }), JSON.stringify({ jarvis: 1, flows: { fdocs: { name: "Spikes", kind: "research" } } }, null, 2));
  await userEvent.click(within(tool()).getByRole("button", { name: "Read the file" }));

  const left = await waitFor(() => within(tool()).getByRole("list", { name: "1 flow left out" }));
  expect([...left.querySelectorAll("li")].map((line) => line.textContent)).toEqual(["Spikes in the file has the id of your flow Docs only, with another kind"]);
  await userEvent.click(within(tool()).getByRole("button", { name: "Stage the import" }));
  await apply();
  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  expect(flowsDocsSent(app)[0]!.layer.flows["fdocs"]).toMatchObject({ name: "Docs only", kind: "code" });
});

test("an import keeps the full prompts set here where the file sets none (Ruling R4)", async () => {
  const app = await openFlows({ inbox: [flowsDoc(SET_HERE)] });
  app.transport.setReply("flows.import", { ok: true, result: IMPORT_KEEPS_PROMPTS });
  app.transport.setReply("prompt.get", { ok: true, result: IMPLEMENT_SET_HERE });
  await open("Import");
  await userEvent.fill(within(tool()).getByRole("textbox", { name: "The flow file" }), FILE);
  await userEvent.click(within(tool()).getByRole("button", { name: "Read the file" }));
  await userEvent.click(within(tool()).getByRole("button", { name: "Stage the import" }));
  await apply();

  await waitFor(() => expect(flowsDocsSent(app)).toHaveLength(1));
  expect(flowsDocsSent(app)[0]!.layer.flows["feature"]?.steps.implement?.prompt).toBe("Implement the issue my way.");
});

test("a_remote_tab_has_no_accept_import_or_save: no Import, no Restore, no Save to the repository (D17)", async () => {
  const app = await openFlows({ inbox: [flowsDoc(QA_OFF, FIRST_AT), flowsDoc(RETRY, SECOND_AT)], role: "remote" });
  app.transport.setReply("flows.history", { ok: true, result: HISTORY_QA_OFF_THEN_RETRY });
  expect(within(tools()).getAllByRole("button").map((button) => button.textContent)).toEqual(["Preview on an issue", "Compare with default", "History", "Export"]);
  expect(tools().querySelector("[data-action=save-to-repository]")).toBeNull();

  await open("History");
  await waitFor(() => expect(tool().querySelectorAll("[data-part=version]")).toHaveLength(2));
  expect(within(tool()).queryByRole("button", { name: /Restore/ })).toBeNull();
});

describe("Save to the repository (D19, Ruling R35)", () => {
  const openSave = () => userEvent.click(within(tools()).getByRole("button", { name: "Save to the repository" }));
  const send = () => userEvent.click(within(tool()).getByRole("button", { name: "Save to the repository" }));
  const saves = (app: Awaited<ReturnType<typeof openFlows>>) => app.transport.sent.filter((request) => request.type === "flows.save");

  test("the link opens the Save page and sends nothing: it shows what goes, then its one button sends flows.save", async () => {
    const app = await openFlows({ inbox: [flowsDoc(QA_OFF)] });
    app.transport.setReply("flows.export", { ok: true, result: EXPORT_QA_OFF });
    app.transport.setFlowsSave({ ok: true, result: SAVED_PR_57 });
    // Board 3.6: "Repository file: none · Save to the repository", the link after the chip.
    const chip = tools().querySelector<HTMLElement>("[data-part=repo-file]")!;
    expect(chip.nextElementSibling?.textContent).toBe("Save to the repository");
    await openSave();

    // What will be written, before the click that writes it: the file's text, the branch and the PR.
    await waitFor(() => expect(tool().querySelector("[data-part=export-text]")?.textContent).toContain('"jarvis": 1'));
    expect(tool().querySelector("[data-part=save-what]")?.textContent).toBe(
      "Save writes this file as .jarvis/flows.json on a new branch jarvis/flows-<its commit> and opens a PR onto the repository's default branch, pushed with your git credentials.",
    );
    expect(saves(app)).toHaveLength(0);

    await send();
    const answer = await waitFor(() => {
      const shown = tool().querySelector<HTMLElement>("[data-part=save-answer]");
      expect(shown).toBeTruthy();
      return shown!;
    });
    expect(answer.textContent).toMatch(/^Saved: PR #57 on jarvis\/flows-[0-9a-f]{12}$/);
    expect(within(tool()).getByRole("link", { name: "Open PR #57" }).getAttribute("href")).toBe("https://github.com/acme/site/pull/57");
    // The answer takes the button's place: one click, one save.
    expect(within(tool()).queryByRole("button", { name: "Save to the repository" })).toBeNull();
    expect(saves(app).map((request) => request.type === "flows.save" && request.repo)).toEqual(["acme/site"]);
    // An action, not a setting: nothing waits for Apply.
    expect(bar()).toBeNull();
  });

  test("with flow changes staged: a gold Apply first line, and the button is off (Save writes the flows in use)", async () => {
    const app = await openFlows({ inbox: [flowsDoc(QA_OFF)] });
    app.transport.setReply("flows.export", { ok: true, result: EXPORT_QA_OFF });
    await userEvent.click(within(flowsPage()).getByRole("switch", { name: "Step 10 Manual QA" }));
    await waitFor(() => expect(bar()).toBeTruthy());
    await openSave();
    const line = await waitFor(() => {
      const shown = tool().querySelector<HTMLElement>("[data-part=apply-first]");
      expect(shown).toBeTruthy();
      return shown!;
    });
    expect(line.textContent).toBe("Apply first: Save writes the flows in use, not the staged changes.");
    expect(getComputedStyle(line).color).toBe("rgb(242, 184, 75)");
    expect((within(tool()).getByRole("button", { name: "Save to the repository" }) as HTMLButtonElement).disabled).toBe(true);
    expect(saves(app)).toHaveLength(0);
  });

  test("the Save page is its repository's: another repository's Flows tab opens on its step list", async () => {
    const app = await openFlows({ more: { "acme/web": SITE["acme/site"] } });
    app.transport.setReply("flows.export", { ok: true, result: EXPORT_NO_FLOWS });
    await openSave();
    await waitFor(() => expect(tool().dataset["tool"]).toBe("Save to the repository"));
    await userEvent.click(section().querySelector<HTMLElement>('[data-repo-tab="acme/web"]')!);
    await waitFor(() => expect(section().querySelector('[data-repo="acme/web"]')).toBeTruthy());
    expect(section().querySelector("[data-part=flow-tool]")).toBeNull();
  });

  test("after Apply the page reads what Save would write again, and its button waits for that read", async () => {
    const app = await openFlows({ inbox: [flowsDoc(QA_OFF)] });
    app.transport.setReply("flows.export", { ok: true, result: EXPORT_QA_OFF });
    await userEvent.click(within(flowsPage()).getByRole("switch", { name: "Step 10 Manual QA" }));
    await openSave();
    await waitFor(() => expect(tool().querySelector("[data-part=export-text]")?.textContent).toContain('"on": false'));
    const button = within(tool()).getByRole("button", { name: "Save to the repository" }) as HTMLButtonElement;
    expect(button.disabled).toBe(true);

    // The engine's answers once the change is taken: its views, and the flow file it would write.
    app.transport.showOnTake(flowCase("FlowTools: Save to the repository (D19, Ruling R35) > after Apply the page reads what Save would write again, and its button waits for that read"));
    app.transport.setReply("flows.export", { ok: true, result: EXPORT_QA_ON });
    await apply();
    // The first moment the button can send, the text is the flows it would write: the applied ones.
    await waitFor(() => expect(button.disabled).toBe(false));
    expect(tool().querySelector("[data-part=export-text]")?.textContent).not.toContain('"on": false');
  });

  test("under the write guard: nothing was written, and its would lines", async () => {
    const app = await openFlows();
    app.transport.setReply("flows.export", { ok: true, result: EXPORT_NO_FLOWS });
    app.transport.setFlowsSave({ ok: true, result: { branch: "jarvis/flows-<commit>", number: null, url: null, held: ["would push jarvis/flows-<commit>", "would open a PR for jarvis/flows-<commit>"] } });
    await openSave();
    await send();
    await waitFor(() => expect(tool().querySelector("[data-part=save-answer]")?.textContent).toBe("Nothing was written: the write guard holds it."));
    expect([...within(tool()).getByRole("list", { name: "The write guard held" }).querySelectorAll("li")].map((line) => line.textContent)).toEqual(["would push jarvis/flows-<commit>", "would open a PR for jarvis/flows-<commit>"]);
  });

  test("the engine's refusals say why: the same file, no git name or email; Export only offers Export", async () => {
    const app = await openFlows();
    app.transport.setReply("flows.export", { ok: true, result: EXPORT_NO_FLOWS });
    const refusedWith = async (message: string) => {
      app.transport.setFlowsSave({ ok: false, error: { code: "invalid", message } });
      await openSave();
      await send();
      await waitFor(() => expect(tool().querySelector("[data-part=save-refused]")?.textContent).toBe(`Not saved: ${message}`));
    };
    await refusedWith("the repository already has this flow file");
    await userEvent.click(within(tool()).getByRole("button", { name: "Close" }));
    await refusedWith("the clone has no git user name or email");
    expect(within(tool()).queryByRole("button", { name: "Open Export" })).toBeNull();
    await userEvent.click(within(tool()).getByRole("button", { name: "Close" }));
    await refusedWith("Export only on this machine");
    await userEvent.click(within(tool()).getByRole("button", { name: "Open Export" }));
    await waitFor(() => expect(tool().querySelector("[data-tool=Export] [data-part=export-text]")?.textContent ?? tool().querySelector("[data-part=export-text]")?.textContent).toContain('"jarvis": 1'));
    expect(tool().dataset["tool"]).toBe("Export");
  });
});
