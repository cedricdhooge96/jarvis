import { screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../index.css";
import sample from "../../../fixtures/samples/question-flow-file.json";
import type { Question } from "../protocol/generated/Question";
import type { RepoEntry } from "../protocol/generated/RepoEntry";
import type { Request } from "../protocol/generated/Request";
import { FIXED_NOW, mountApp, seeded, unmountAll } from "./test-support";

afterEach(unmountAll);

/*
 * The repository's flow file card (board 3.8, D18, spec §9.5): a gold QUESTION card. The first file asks Use it, Not
 * now or Show all; a changed one Accept or Keep my version. Every command and text the file would run new is named in
 * mono before the Yes; a remote tab may not accept (D17).
 */

const CONNECTED: RepoEntry = { state: "confirmed", proposal: null, connectedAt: new Date(FIXED_NOW - 3_600_000).toISOString() };
const ASKED = new Date(FIXED_NOW - 60_000).toISOString();
const FIRST = { ...(sample as unknown as Extract<Question, { kind: "flowFile" }>), askedAt: ASKED };
const CHANGED: Extract<Question, { kind: "flowFile" }> = {
  ...FIRST,
  blob: "9b8c7d6e5f4a39281706f5e4d3c2b1a098765432",
  changes: [{ key: "feature.own", step: "o2", from: null, to: "Command · pnpm db:reset before the PR" }],
  newCommands: ["pnpm db:reset"],
  first: false,
};

const seed = (question: Extract<Question, { kind: "flowFile" }>) => seeded({ repos: { "acme/demo": CONNECTED }, questions: { "flow-file-acme--demo-1": question } });
const card = () => screen.getByTestId("question-flow-file-acme--demo-1");
const answers = (sent: readonly Request[]) => sent.flatMap((request) => (request.type === "inbox.add" && request.doc.kind === "answer" ? [request.doc.answer] : []));

test("the_file_card_names_each_new_command: board 3.8's first card, its differences and each new command in mono", async () => {
  const app = mountApp({ fixture: seed(FIRST) });
  await screen.findByTestId("question-flow-file-acme--demo-1");

  // A gold QUESTION card (board 0.1: the user acts), the repository's, its head board 3.8's.
  expect(card().firstElementChild!.textContent).toMatch(/^QUESTION · acme\/demo · flow file/);
  expect(getComputedStyle(card().firstElementChild!).color).toBe("rgb(242, 184, 75)");
  expect(within(card()).getByRole("heading").textContent).toBe("acme/demo has a flow file. Use the repository's flow?");
  expect(card().textContent).toContain(".jarvis/flows.json · 3 differences from your flow");
  const lines = within(card()).getByRole("list", { name: "3 differences from your flow" });
  expect([...lines.querySelectorAll("li")].map((line) => line.dataset["mark"] + " " + line.lastElementChild!.lastChild!.textContent)).toEqual([
    "changed Implement, tests first: Your instructions the default → Keep each change small.",
    "added Command · npm run lint after Implement",
    "changed Review: off",
  ]);
  // Every new command and text before the Yes, in mono (spec §9.5, Review Focus 3).
  const commands = within(card()).getByRole("list", { name: "1 new command and 1 changed text would run" });
  expect([...commands.querySelectorAll("li")].map((line) => line.textContent)).toEqual(["Implement, tests first: instructions", "npm run lint"]);
  expect(getComputedStyle(commands).fontFamily).toMatch(/Mono/);
  // Show all shows only where the card folds lines away (three here: none).
  expect(within(card()).getAllByRole("button").map((button) => button.textContent)).toEqual(["Use it", "Not now"]);

  await userEvent.click(within(card()).getByRole("button", { name: "Use it" }));
  await waitFor(() => expect(answers(app.transport.sent)).toEqual(["Use it"]));
});

test("Show all opens every difference; the folded card shows three", async () => {
  const many = { ...FIRST, changes: [...FIRST.changes, { key: "feature.checks.ifFails", step: "checks", from: "stop", to: "retry" }, { key: "feature.merge.decides", step: "merge", from: "You", to: "Auto" }] };
  const app = mountApp({ fixture: seed(many) });
  await screen.findByTestId("question-flow-file-acme--demo-1");
  const list = () => within(card()).getByRole("list", { name: "5 differences from your flow" });

  expect(list().querySelectorAll("li")).toHaveLength(3);
  await userEvent.click(within(card()).getByRole("button", { name: "Show all" }));
  expect(list().querySelectorAll("li")).toHaveLength(5);
  expect(within(card()).getByRole("button", { name: "Show fewer" }).getAttribute("aria-expanded")).toBe("true");
  // A fold of the card's own: it answers nothing.
  expect(answers(app.transport.sent)).toEqual([]);
});

test("a changed file asks Accept or Keep my version, the new command named over its box", async () => {
  const app = mountApp({ fixture: seed(CHANGED) });
  await screen.findByTestId("question-flow-file-acme--demo-1");

  expect(within(card()).getByRole("heading").textContent).toBe("The repository's flow file changed. 1 new command would run:");
  // Board 3.8's later card: the title counts it, its mono box names it first.
  const commands = card().querySelector<HTMLElement>("[data-part=new-commands] p")!;
  expect(commands.textContent).toBe("pnpm db:reset");
  expect(getComputedStyle(commands).fontFamily).toMatch(/Mono/);
  expect(card().querySelector("[data-part=new-commands]")!.compareDocumentPosition(card().querySelector("[data-part=file-changes]")!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(within(card()).getAllByRole("button").map((button) => button.textContent)).toEqual(["Accept", "Keep my version"]);
  // Board 3.8: the later card's Accept is outlined gold (`btn gold`), only the first card's Use it is filled.
  const accept = within(card()).getByRole("button", { name: "Accept" });
  expect([getComputedStyle(accept).color, getComputedStyle(accept).borderTopColor]).toEqual(["rgb(242, 184, 75)", "rgb(242, 184, 75)"]);
  expect(getComputedStyle(accept).backgroundColor).not.toBe("rgb(242, 184, 75)");
  await userEvent.click(within(card()).getByRole("button", { name: "Keep my version" }));
  await waitFor(() => expect(answers(app.transport.sent)).toEqual(["Keep my version"]));
});

test("a file that changes only texts counts them apart from the commands (M2)", async () => {
  const texts = { ...CHANGED, changes: [{ key: "feature.plan.prompt", step: "plan", from: "set", to: "changed" }], newCommands: ["prompt of Plan", "pnpm db:reset"] };
  mountApp({ fixture: seed(texts) });
  await screen.findByTestId("question-flow-file-acme--demo-1");

  expect(within(card()).getByRole("heading").textContent).toBe("The repository's flow file changed. 1 new command and 1 changed text would run:");
});

test("a_remote_tab_has_no_accept_import_or_save: the card says the Yes is the desktop's", async () => {
  mountApp({ fixture: seed(CHANGED), role: "remote" });
  await screen.findByTestId("question-flow-file-acme--demo-1");

  expect(within(card()).queryByRole("button", { name: "Accept" })).toBeNull();
  expect(within(card()).getAllByRole("button").map((button) => button.textContent)).toEqual(["Keep my version"]);
  expect(card().querySelector("[data-part=at-the-desktop]")?.textContent).toBe("Accept the flow file at the desktop: it changes what Jarvis runs.");
});

test("the card names each flow the engine left out of the offer (Rulings R32, R36)", async () => {
  const leftOut = { ...FIRST, leftOut: ["Spikes in the file has the id of your flow Docs only, with another kind"] };
  mountApp({ fixture: seed(leftOut) });
  await screen.findByTestId("question-flow-file-acme--demo-1");

  const list = within(card()).getByRole("list", { name: "1 flow left out" });
  expect([...list.querySelectorAll("li")].map((line) => line.textContent)).toEqual(["Spikes in the file has the id of your flow Docs only, with another kind"]);
  // Named before the Yes: above the actions.
  expect(list.compareDocumentPosition(card().querySelector("[data-part=file-actions]")!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  // None left out: no list.
  unmountAll();
  mountApp({ fixture: seed(FIRST) });
  await screen.findByTestId("question-flow-file-acme--demo-1");
  expect(card().querySelector("[data-part=left-out]")).toBeNull();
});

test("a removed file asks Accept or Keep my version, its lines what would go (Ruling R34)", async () => {
  const removed = { ...CHANGED, blob: "none", changes: [{ key: "feature.qa.on", step: "qa", from: "on", to: null }, { key: "fdocs", step: null, from: "Docs only", to: null }], newCommands: [] };
  const app = mountApp({ fixture: seed(removed) });
  await screen.findByTestId("question-flow-file-acme--demo-1");

  expect(card().firstElementChild!.textContent).toMatch(/^QUESTION · acme\/demo · flow file removed/);
  expect(within(card()).getByRole("heading").textContent).toBe("The repository's flow file was removed. Accept drops its flows:");
  expect(card().textContent).toContain(".jarvis/flows.json · What would go");
  const lines = within(card()).getByRole("list", { name: "2 differences from your flow" });
  expect([...lines.querySelectorAll("li")].map((line) => line.dataset["mark"])).toEqual(["changed", "removed"]);
  expect(within(card()).getAllByRole("button").map((button) => button.textContent)).toEqual(["Accept", "Keep my version"]);
  await userEvent.click(within(card()).getByRole("button", { name: "Accept" }));
  await waitFor(() => expect(answers(app.transport.sent)).toEqual(["Accept"]));
});

test("after a Yes the engine took superseded, the card shows itself again with the new offer (Ruling R37)", async () => {
  const again = new Date(FIXED_NOW - 30_000).toISOString();
  const asked = { ...FIRST, askedAt: again, leftOut: ["Spikes in the file has the id of your flow Docs only, with another kind"] };
  const answer = { id: `${Date.parse(ASKED) + 1}-answer-a`, kind: "answer", question: "flow-file-acme--demo-1", questionAskedAt: ASKED, answer: "Use it", attachments: [], at: ASKED, doneAt: again, note: "superseded" };
  const app = mountApp({ fixture: seeded({ repos: { "acme/demo": CONNECTED }, questions: { "flow-file-acme--demo-1": asked }, inbox: [answer as never] }) });
  await screen.findByTestId("question-flow-file-acme--demo-1");

  // Open again, its Yes there, the new left-out line named, and why the first Yes was not taken.
  expect(within(card()).getAllByRole("button").map((button) => button.textContent)).toEqual(["Use it", "Not now"]);
  expect(within(card()).getByRole("list", { name: "1 flow left out" })).toBeTruthy();
  expect(card().querySelector("[data-part=superseded]")?.textContent).toBe("Your Yes was not taken: the flows changed since this card was asked. Here is what it offers now.");
  await userEvent.click(within(card()).getByRole("button", { name: "Use it" }));
  await waitFor(() => expect(app.transport.sent.flatMap((request) => (request.type === "inbox.add" && request.doc.kind === "answer" ? [request.doc.questionAskedAt] : []))).toEqual([again]));
});
