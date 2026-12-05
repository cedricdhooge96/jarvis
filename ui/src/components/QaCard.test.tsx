import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Item } from "../protocol/generated/Item";
import type { Question } from "../protocol/generated/Question";
import type { Request } from "../protocol/generated/Request";
import { FIXED_NOW, mountApp, OTHER_ITEM, pasteFiles, pasteNothing, SAMPLES, seedWith, unmountAll, type Mounted } from "./test-support";

afterEach(unmountAll);

const ID = "acme-demo-101-1";
const WITH_QA = seedWith({ questions: { [ID]: { ...SAMPLES.qa, askedAt: SAMPLES.batch.lastWake } as Question } });

/**
 * A QA plan is its own type (improvements item 1): its frame in the QA tone and nothing in it in a Question's. This
 * file loads no stylesheet (the hive's folds would hide cells it clicks), so it reads the tone, and `Card.test.tsx` the colour.
 */
function inQaTone(frame: HTMLElement): boolean {
  return frame.classList.contains("border-state-qa") && !frame.outerHTML.includes("state-question");
}

function card(): HTMLElement {
  return screen.getByTestId(`question-${ID}`);
}

/** The open test: the list item marked as the current step. */
function openTest(): HTMLElement {
  const open = card().querySelector<HTMLElement>('[aria-current="step"]');
  if (!open) {
    throw new Error("no open test");
  }
  return open;
}

function mark(verdict: "Pass" | "Fail"): HTMLButtonElement {
  return within(openTest()).getByRole("button", { name: verdict });
}

function sendResults(): HTMLButtonElement {
  return within(card()).getByRole("button", { name: "Send results" });
}

function answers(app: Mounted) {
  return app.transport.sent.flatMap((request) => (request.type === "inbox.add" && request.doc.kind === "answer" ? [request.doc] : []));
}

test("opens the first untested QA test, and sends the marks once a test fails", async () => {
  const app = mountApp({ fixture: WITH_QA });
  await screen.findByTestId(`question-${ID}`);
  expect(card().firstElementChild?.firstElementChild?.textContent).toBe("QA · demo-101");
  expect(inQaTone(card())).toBe(true);
  // Task 16: an open QA card glows in its kind's colour, and its head's two parts wear it.
  expect(card().classList.contains("animate-card-glow")).toBe(true);
  expect(card().firstElementChild?.classList.contains("text-state-qa")).toBe(true);
  expect(card().firstElementChild?.outerHTML).not.toMatch(/text-fg-muted|state-question/);
  expect(openTest().classList.contains("border-state-qa")).toBe(true);
  expect(openTest().textContent).toContain("QA1");
  expect(sendResults().id).toBe(`qa-send-${ID}`);
  expect(sendResults().disabled).toBe(true);
  expect(card().textContent).toContain("0 of 5 tested");

  await act(async () => fireEvent.click(mark("Pass")));
  expect(openTest().textContent).toContain("QA2");
  const first = within(card()).getByRole("button", { name: /^QA1/ });
  expect([first.getAttribute("aria-expanded"), first.lastElementChild?.textContent]).toEqual(["false", "Pass"]);

  await act(async () => fireEvent.click(mark("Fail")));
  await userEvent.type(within(openTest()).getByRole("textbox", { name: "What went wrong in QA2" }), "All 240 runs.");
  expect(card().textContent).toContain("2 of 5 tested1 pass1 fail");
  await act(async () => fireEvent.click(sendResults()));

  await waitFor(() => expect(answers(app)).toHaveLength(1));
  expect(answers(app)[0]).toMatchObject({ question: ID, answer: "QA1 PASS\nQA2 FAIL: All 240 runs." });
});

/**
 * Issue #95: a round 2 after a fix. QA1 is a kept pass from round 1 on 4f2c1ab, QA2 is asked again with its reason, and
 * the rest are kept too: the card opens QA2 with why, and the tester can open QA1 and run it again.
 */
test("a round 2 card shows each kept pass with its round and commit, says why a test is asked again, and runs a kept test again", async () => {
  const sample = SAMPLES.qa as Extract<Question, { kind: "qa" }>;
  const kept = { result: "pass" as const, kept: { round: 1, sha: "4f2c1ab9d0e1" } };
  const round2 = {
    ...sample,
    round: 2,
    env: { ...sample.env, sha: "5a6b7c8" },
    askedAt: SAMPLES.batch.lastWake,
    tests: sample.tests.map((test) =>
      test.id === "QA2" ? { ...test, why: "The fix changed which rows Export writes." } : { ...test, ...kept },
    ),
  } as Question;
  const app = mountApp({ fixture: seedWith({ questions: { [ID]: round2 } }) });
  await screen.findByTestId(`question-${ID}`);

  // The kept tests are marked Pass already; QA2 opens, with its reason above its verdicts.
  expect(openTest().textContent).toContain("QA2");
  const why = openTest().querySelector("[data-part=qa-why]");
  expect(why?.textContent).toBe("Why this testThe fix changed which rows Export writes.");
  expect(card().textContent).toContain("4 of 5 tested4 pass");
  const first = within(card()).getByRole("button", { name: /^QA1/ });
  expect(first.querySelector("[data-part=qa-kept]")?.textContent).toBe("Kept from round 1 · 4f2c1ab");
  expect(first.lastElementChild?.textContent).toBe("Pass");

  // Run QA1 again: it opens with its kept pass pressed and its round in its meta line; a Fail replaces the pass.
  await act(async () => fireEvent.click(first));
  expect(openTest().textContent).toContain("QA1");
  expect(openTest().textContent).toContain("A1 · admin · Kept from round 1 · 4f2c1ab");
  expect(openTest().querySelector("[data-part=qa-why]")).toBeNull();
  expect(mark("Pass").getAttribute("aria-pressed")).toBe("true");
  await act(async () => fireEvent.click(mark("Fail")));
  await userEvent.type(within(openTest()).getByRole("textbox", { name: "What went wrong in QA1" }), "Export moved.");
  expect(openTest().textContent).not.toContain("Kept from round");
  await act(async () => fireEvent.click(sendResults()));

  await waitFor(() => expect(answers(app)).toHaveLength(1));
  expect(answers(app)[0]).toMatchObject({ question: ID, answer: "QA1 FAIL: Export moved.\nQA3 PASS\nQA4 PASS\nQA5 PASS" });
});

test("keeps Send results off until every QA test is marked or one fails", async () => {
  const app = mountApp({ fixture: WITH_QA });
  await screen.findByTestId(`question-${ID}`);

  await act(async () => fireEvent.click(mark("Pass")));
  await act(async () => fireEvent.click(sendResults()));

  expect(sendResults().disabled).toBe(true);
  expect(card().textContent).toContain("Mark every test, or fail one, to send.");
  expect(answers(app)).toEqual([]);
});

test("QA focus moves to the opened test's Pass, a failed test's note, the next test's Pass, then Send results", async () => {
  const two = { ...SAMPLES.qa, askedAt: SAMPLES.batch.lastWake } as Extract<Question, { kind: "qa" }>;
  mountApp({ fixture: seedWith({ questions: { [ID]: { ...two, tests: two.tests.slice(0, 2) } } }) });
  await screen.findByTestId(`question-${ID}`);

  // Opening a shut test puts the focus on its Pass.
  await userEvent.click(within(card()).getByRole("button", { name: /^QA2/ }));
  expect(document.activeElement).toBe(mark("Pass"));
  expect(openTest().textContent).toContain("QA2");

  // A Fail puts it in the note (2244); a Pass on the next test, then Send results (2250).
  await userEvent.click(mark("Fail"));
  expect(document.activeElement).toBe(within(openTest()).getByRole("textbox", { name: "What went wrong in QA2" }));
  await userEvent.click(within(card()).getByRole("button", { name: /^QA1/ }));
  await userEvent.click(mark("Pass"));
  expect(document.activeElement).toBe(sendResults());
  expect(sendResults().disabled).toBe(false);
});

describe("Next on a failed test", () => {
  function noteField(testId: string): HTMLTextAreaElement {
    return within(openTest()).getByRole("textbox", { name: `What went wrong in ${testId}` });
  }

  function next(): HTMLButtonElement {
    return within(openTest()).getByRole("button", { name: "Next" });
  }

  function shutRow(testId: string): HTMLButtonElement {
    return within(card()).getByRole("button", { name: new RegExp(`^${testId}`) });
  }

  test("folds the test with its fail mark and note, and opens the next test at its Pass, as a Pass does", async () => {
    mountApp({ fixture: WITH_QA });
    await screen.findByTestId(`question-${ID}`);
    await userEvent.click(mark("Pass"));
    await userEvent.click(mark("Fail"));
    await userEvent.type(noteField("QA2"), "All 240 runs.");
    // Tests are left unmarked: Next, never Done.
    expect(within(openTest()).queryByRole("button", { name: "Done" })).toBeNull();

    await userEvent.click(next());

    expect(openTest().textContent).toContain("QA3");
    expect(document.activeElement).toBe(mark("Pass"));
    expect(shutRow("QA2").getAttribute("aria-expanded")).toBe("false");
    expect(shutRow("QA2").textContent).toMatch(/All 240 runs\.Fail$/);
    expect(card().textContent).toContain("2 of 5 tested1 pass1 fail");
  });

  test("shows no Next on an open test that is not failed", async () => {
    mountApp({ fixture: WITH_QA });
    await screen.findByTestId(`question-${ID}`);

    expect(within(openTest()).queryByRole("button", { name: "Next" })).toBeNull();
  });

  test("is Done on the last test left unmarked, and moves the focus to Send results", async () => {
    const two = { ...SAMPLES.qa, askedAt: SAMPLES.batch.lastWake } as Extract<Question, { kind: "qa" }>;
    mountApp({ fixture: seedWith({ questions: { [ID]: { ...two, tests: two.tests.slice(0, 2) } } }) });
    await screen.findByTestId(`question-${ID}`);
    await userEvent.click(mark("Pass"));
    await userEvent.click(mark("Fail"));
    await userEvent.type(noteField("QA2"), "Wrong rows.");
    expect(within(openTest()).queryByRole("button", { name: "Next" })).toBeNull();

    await userEvent.click(within(openTest()).getByRole("button", { name: "Done" }));

    expect(card().querySelector('[aria-current="step"]')).toBeNull();
    expect(document.activeElement).toBe(sendResults());
    expect(sendResults().disabled).toBe(false);
  });

  test("Ctrl+Enter in the note is Next, and Enter keeps a line break that the answer sends", async () => {
    const app = mountApp({ fixture: WITH_QA });
    await screen.findByTestId(`question-${ID}`);
    await userEvent.click(mark("Fail"));
    await userEvent.type(noteField("QA1"), "The filter is lost.{Enter}After a reload.");

    await userEvent.keyboard("{Control>}{Enter}{/Control}");

    expect(openTest().textContent).toContain("QA2");
    await userEvent.click(sendResults());
    await waitFor(() => expect(answers(app)).toHaveLength(1));
    expect(answers(app)[0]).toMatchObject({ answer: "QA1 FAIL: The filter is lost.\nAfter a reload." });
  });

  test("folds a FAIL with no note, which the answer writes as such", async () => {
    const app = mountApp({ fixture: WITH_QA });
    await screen.findByTestId(`question-${ID}`);
    await userEvent.click(mark("Fail"));

    await userEvent.click(next());

    expect(openTest().textContent).toContain("QA2");
    expect(shutRow("QA1").lastElementChild?.textContent).toBe("Fail");
    await userEvent.click(sendResults());
    await waitFor(() => expect(answers(app)).toHaveLength(1));
    expect(answers(app)[0]).toMatchObject({ answer: "QA1 FAIL: no note" });
  });

  test("a folded failed test opens again at its note, whose edit its row shows once folded again", async () => {
    mountApp({ fixture: WITH_QA });
    await screen.findByTestId(`question-${ID}`);
    await userEvent.click(mark("Fail"));
    await userEvent.type(noteField("QA1"), "Wrong rows.");
    await userEvent.click(next());

    await userEvent.click(shutRow("QA1"));

    expect(openTest().textContent).toContain("QA1");
    expect(document.activeElement).toBe(noteField("QA1"));
    expect(noteField("QA1").value).toBe("Wrong rows.");
    // The caret after the note's text, so what the user types adds to it.
    expect([noteField("QA1").selectionStart, noteField("QA1").selectionEnd]).toEqual(["Wrong rows.".length, "Wrong rows.".length]);
    await userEvent.keyboard(" Twice.");
    await userEvent.click(next());
    expect(openTest().textContent).toContain("QA2");
    expect(shutRow("QA1").textContent).toContain("Wrong rows. Twice.Fail");
  });
});

describe("Not testable and a note on a pass (issue #82)", () => {
  const TWO = { ...SAMPLES.qa, askedAt: SAMPLES.batch.lastWake } as Extract<Question, { kind: "qa" }>;
  const WITH_TWO = seedWith({ questions: { [ID]: { ...TWO, tests: TWO.tests.slice(0, 2) } } });

  test("a Not testable test needs its reason, is not counted as tested, and is sent as NOT TESTABLE", async () => {
    const app = mountApp({ fixture: WITH_TWO });
    await screen.findByTestId(`question-${ID}`);
    await userEvent.click(mark("Pass"));
    await userEvent.click(within(openTest()).getByRole("button", { name: "Not testable" }));

    const reason = within(openTest()).getByRole("textbox", { name: "Why QA2 cannot be tested" });
    expect(document.activeElement).toBe(reason);
    expect(within(openTest()).getByRole<HTMLButtonElement>("button", { name: "Done" }).disabled).toBe(true);
    expect(sendResults().disabled).toBe(true);
    expect(card().textContent).toContain("Give each Not testable test its reason to send.");

    await userEvent.type(reason, "Only unit tests reach it.");
    await userEvent.click(within(openTest()).getByRole("button", { name: "Done" }));

    expect(within(card()).getByRole("button", { name: /^QA2/ }).textContent).toMatch(/Only unit tests reach it\.Not testable$/);
    expect(card().textContent).toContain("1 of 2 tested1 pass1 not testable");
    await userEvent.click(sendResults());
    await waitFor(() => expect(answers(app)).toHaveLength(1));
    expect(answers(app)[0]).toMatchObject({ answer: "QA1 PASS\nQA2 NOT TESTABLE: Only unit tests reach it." });
  });

  test("a note typed before Pass goes with the pass, and its row shows it", async () => {
    const app = mountApp({ fixture: WITH_TWO });
    await screen.findByTestId(`question-${ID}`);

    await userEvent.type(within(openTest()).getByRole("textbox", { name: "Note on QA1 (optional)" }), "Only on Chrome.");
    await userEvent.click(mark("Pass"));
    await userEvent.click(mark("Pass"));

    expect(within(card()).getByRole("button", { name: /^QA1/ }).textContent).toMatch(/Only on Chrome\.Pass$/);
    await userEvent.click(sendResults());
    await waitFor(() => expect(answers(app)).toHaveLength(1));
    expect(answers(app)[0]).toMatchObject({ answer: "QA1 PASS: Only on Chrome.\nQA2 PASS" });
  });
});

test("keeps the QA marks, a fail note and the open test while another item is selected", async () => {
  mountApp({ fixture: seedWith({ items: { "acme-demo-102": OTHER_ITEM }, questions: { [ID]: { ...SAMPLES.qa, askedAt: SAMPLES.batch.lastWake } as Question } }) });
  await screen.findByTestId(`question-${ID}`);
  await userEvent.click(mark("Pass"));
  await userEvent.click(mark("Fail"));
  await userEvent.type(within(openTest()).getByRole("textbox", { name: "What went wrong in QA2" }), "All 240 runs.");
  // The user opens a later test: QA2's mark and note stay on its line.
  await userEvent.click(within(card()).getByRole("button", { name: /^QA4/ }));

  await userEvent.click(screen.getByTestId("hex-acme-demo-102"));
  expect(screen.queryByTestId(`question-${ID}`)).toBeNull();
  await userEvent.click(screen.getByTestId("hex-acme-demo-101"));

  expect(openTest().textContent).toContain("QA4");
  expect(within(card()).getByRole("button", { name: /^QA1/ }).lastElementChild?.textContent).toBe("Pass");
  expect(within(card()).getByRole("button", { name: /^QA2/ }).textContent).toContain("All 240 runs.Fail");
  expect(card().textContent).toContain("2 of 5 tested1 pass1 fail");
});

describe("an answered QA card", () => {
  const ANSWER = "QA1 PASS\nQA2 FAIL: All 240 runs.\nThe filter is lost.";
  const ANSWERED = seedWith({
    questions: { [ID]: SAMPLES.qa },
    inbox: [
      {
        ...SAMPLES.answer,
        id: "1793352900000-answer-qa",
        question: ID,
        questionAskedAt: SAMPLES.qa.askedAt,
        answer: ANSWER,
        attachments: [{ id: "a".repeat(32), name: "shot.png", contentType: "image/png", sizeBytes: 2048 }],
      } as InboxEntry,
    ],
  });

  /** Opens the answered Question's row to its read-only card. */
  async function openRow(): Promise<HTMLElement> {
    fireEvent.click(await screen.findByRole("button", { name: /^Answered/ }));
    return screen.findByTestId(`question-${ID}`);
  }

  test("shows every test with its steps, expected result and the user's verdict, read-only", async () => {
    const app = mountApp({ fixture: ANSWERED });
    await app.transport.putAsset({ id: "a".repeat(32), name: "shot.png", contentType: "" }, new Uint8Array([1, 2, 3]), "seed-shot");
    const answered = await openRow();

    expect(answered.firstElementChild?.firstElementChild?.textContent).toBe("QA · demo-101");
    expect(inQaTone(answered)).toBe(true);
    // An answered plan takes no answer: it does not glow.
    expect(answered.className).not.toContain("animate-card-glow");
    expect(answered.textContent).toContain(SAMPLES.qa.question);
    expect(answered.textContent).toContain("4f2c1ab");
    expect(answered.textContent).not.toContain(SAMPLES.item.tldr);
    const tests = within(answered).getByRole("list", { name: "Tests" });
    const rows = within(tests).getAllByRole("listitem").filter((row) => row.parentElement === tests);
    expect(rows).toHaveLength(5);
    for (const [index, test] of SAMPLES.qa.tests.entries()) {
      const row = rows[index] as HTMLElement;
      expect(row.textContent).toContain(test.title);
      expect(row.textContent).toContain(`Expected${test.expected}`);
      expect(within(row).getAllByRole("listitem").map((step) => step.textContent)).toEqual(test.steps);
    }
    expect(rows[0]?.textContent).toContain("Pass");
    expect(rows[1]?.textContent).toContain("Fail");
    expect(rows[1]?.textContent).toContain("All 240 runs.\nThe filter is lost.");
    expect(rows[2]?.textContent).not.toMatch(/Pass|Fail/);
    expect(answered.textContent).toContain("2 of 5 tested1 pass1 fail");
    expect(within(within(answered).getByRole("list", { name: "Attachments" })).getByRole("img", { name: "shot.png" })).toBeTruthy();

    // Nothing answers it again; an attached picture's thumbnail only opens the image viewer (3c Task 5).
    expect(answered.querySelector("textarea, input")).toBeNull();
    expect(within(answered).getAllByRole("button").map((button) => button.getAttribute("aria-label"))).toEqual(["View shot.png"]);
    expect(answered.querySelector('[aria-current="step"]')).toBeNull();
    expect(answered.textContent).not.toContain("Send results");
    expect(answered.textContent).not.toContain("Mark every test");
  });
});

describe("the Open link", () => {
  const ON_HOST = (worker: Item["worker"]) =>
    seedWith({
      items: { "acme-demo-101": { ...SAMPLES.item, worker } },
      questions: { [ID]: { ...SAMPLES.qa, askedAt: SAMPLES.batch.lastWake } as Question },
    });
  const openLink = () => within(card()).getByRole("link");
  const withAddress = (qaAddress: string | null): Request => ({
    type: "hosts.set",
    req: "h1",
    hosts: [{ name: "This machine", kind: { type: "local" }, settings: { claudePath: null, ghPath: null, cloneRoots: [], qaAddress, agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 } }],
  });

  test("takes the QA address of the host the Worker runs on, and follows a change of it", async () => {
    const app = mountApp({ fixture: ON_HOST({ state: "blocked", port: 3101, host: "This machine" }) });
    await screen.findByTestId(`question-${ID}`);
    expect(openLink().getAttribute("href")).toBe("http://localhost:3101/runs");

    await act(async () => void (await app.transport.send(withAddress("acme-box.ts.net"))));
    await waitFor(() => expect(openLink().getAttribute("href")).toBe("http://acme-box.ts.net:3101/runs"));
    expect(openLink().textContent).toBe("acme-box.ts.net:3101/runs");

    await act(async () => void (await app.transport.send(withAddress(null))));
    await waitFor(() => expect(openLink().getAttribute("href")).toBe("http://localhost:3101/runs"));
  });

  test("on a remote client a host with no QA address gets the note, not a dead local link; its address brings the link", async () => {
    const app = mountApp({ fixture: ON_HOST({ state: "blocked", port: 3101, host: "This machine" }), role: "remote" });
    await screen.findByTestId(`question-${ID}`);
    expect(within(card()).queryByRole("link")).toBeNull();
    expect(card().textContent).toContain("localhost:3101/runs");
    expect(within(card()).getByText("This link opens only on the desktop, or set a QA address.")).toBeTruthy();

    // The engine refuses a remote `hosts.set`; the desktop sets the address, and the snapshot carries it here.
    await act(async () => void (await app.transport.send(withAddress("acme-box.ts.net"))));
    await waitFor(() => expect(openLink().getAttribute("href")).toBe("http://acme-box.ts.net:3101/runs"));
    expect(card().textContent).not.toContain("opens only on the desktop");
  });

  test("on the desktop the same link opens as written", async () => {
    mountApp({ fixture: ON_HOST({ state: "blocked", port: 3101, host: "This machine" }) });
    await screen.findByTestId(`question-${ID}`);
    expect(openLink().getAttribute("href")).toBe("http://localhost:3101/runs");
    expect(card().textContent).not.toContain("opens only on the desktop");
  });

  test("a Worker with no host shows the URL as written", async () => {
    const app = mountApp({ fixture: ON_HOST({ state: "blocked", port: 3101 }) });
    await screen.findByTestId(`question-${ID}`);
    await act(async () => void (await app.transport.send(withAddress("acme-box.ts.net"))));
    expect(openLink().getAttribute("href")).toBe("http://localhost:3101/runs");
  });

  test("a scheme in capitals is still a link, shown without it", async () => {
    const qa = { ...SAMPLES.qa, askedAt: SAMPLES.batch.lastWake, env: { ...SAMPLES.qa.env, url: "HTTPS://acme.example/runs" } } as Question;
    mountApp({ fixture: seedWith({ questions: { [ID]: qa } }) });
    await screen.findByTestId(`question-${ID}`);
    expect(openLink().getAttribute("href")).toBe("HTTPS://acme.example/runs");
    expect(openLink().textContent).toBe("acme.example/runs");
  });

  test("an answered plan shows the same link", async () => {
    const answer = { ...SAMPLES.answer, id: "1793352900000-answer-qa", question: ID, questionAskedAt: SAMPLES.qa.askedAt, answer: "QA1 PASS" } as InboxEntry;
    const app = mountApp({
      fixture: seedWith({
        items: { "acme-demo-101": { ...SAMPLES.item, worker: { state: "working", port: 3101, host: "This machine" } } },
        questions: { [ID]: SAMPLES.qa },
        inbox: [answer],
      }),
    });
    await act(async () => void (await app.transport.send(withAddress("acme-box.ts.net"))));
    fireEvent.click(await screen.findByRole("button", { name: /^Answered/ }));
    await screen.findByTestId(`question-${ID}`);
    await waitFor(() => expect(openLink().getAttribute("href")).toBe("http://acme-box.ts.net:3101/runs"));
  });
});

describe("a failed test's note takes a paste, as the card's other fields do", () => {
  async function failFirstTest() {
    await screen.findByTestId(`question-${ID}`);
    await act(async () => fireEvent.click(mark("Fail")));
    const note = card().querySelector<HTMLTextAreaElement>("[data-qa-note]");
    if (!note) {
      throw new Error("no fail note");
    }
    return note;
  }

  test("a pasted file lands in the card's files", async () => {
    mountApp({ fixture: WITH_QA });
    const note = await failFirstTest();

    expect(pasteFiles(note, [new File(["png-bytes"], "shot.png", { type: "image/png" })])).toBe(false);

    expect(within(card()).getByRole("button", { name: "Remove shot.png" })).toBeTruthy();
  });

  test("a paste that carries nothing asks the shell for the clipboard's picture", async () => {
    const app = mountApp({ fixture: WITH_QA });
    app.shellFake.clipboard.image = new File([new Uint8Array([0x89, 0x50, 0x4e, 0x47])], "image.png", { type: "image/png" });
    const note = await failFirstTest();

    pasteNothing(note);

    await waitFor(() => expect(within(card()).getByRole("button", { name: "Remove image.png" })).toBeTruthy());
    expect(app.shellFake.calls.clipboardImage).toBe(1);
  });
});

// Issue #67: Run automated QA, its state line, and a card the run came back on.

import automatedJson from "../../../fixtures/samples/question-qa-automated.json";
import runningJson from "../../../fixtures/samples/question-qa-running.json";

const AUTOMATED = { ...automatedJson, askedAt: SAMPLES.batch.lastWake } as Question;
const RUNNING = { ...runningJson, askedAt: SAMPLES.batch.lastWake } as Question;

function runButton(): HTMLButtonElement {
  return within(card()).getByRole("button", { name: "Run automated QA" });
}

function commands(app: Mounted) {
  return app.transport.sent.flatMap((request) => (request.type === "inbox.add" && request.doc.kind === "command" ? [request.doc] : []));
}

describe("Run automated QA (issue #67)", () => {
  test("its press sends the command on the card's Item, and the card stays open with nothing answered", async () => {
    const app = mountApp({ fixture: WITH_QA });
    await screen.findByTestId(`question-${ID}`);
    expect(runButton().id).toBe(`qa-run-${ID}`);
    expect(within(card()).queryByRole("status")).toBeNull();

    await act(async () => fireEvent.click(runButton()));

    await waitFor(() => expect(commands(app)).toHaveLength(1));
    expect(commands(app)[0]).toMatchObject({ type: "runAutomatedQa", item: "acme-demo-101" });
    expect(answers(app)).toEqual([]);
    expect(card().textContent).toContain("0 of 5 tested");
  });

  test("while it runs the card says so, its button waits, and the hand path stays", async () => {
    mountApp({ fixture: seedWith({ questions: { [ID]: RUNNING } }) });
    await screen.findByTestId(`question-${ID}`);

    expect(within(card()).getByRole("status").textContent).toBe("Automated QA running");
    expect(runButton().disabled).toBe(true);
    expect(mark("Pass").disabled).toBe(false);
  });

  test("a failed run says why, and Run automated QA can go again", async () => {
    const failed = { ...RUNNING, automated: { kind: "failed", at: "2026-10-29T10:31:00Z", reason: "the QA card has no address to open" } } as Question;
    mountApp({ fixture: seedWith({ questions: { [ID]: failed } }) });
    await screen.findByTestId(`question-${ID}`);

    expect(within(card()).getByRole("status").textContent).toBe("Automated QA failed · the QA card has no address to open");
    expect(runButton().disabled).toBe(false);
  });

  test("a run that came back pre-fills each verdict with its evidence and screenshot, and the user's answer goes", async () => {
    const app = mountApp({ fixture: WITH_QA });
    await screen.findByTestId(`question-${ID}`);
    const shot = { id: "qa-acme-demo-101-1-1793269860000-QA1.jpg", name: "QA1.jpg", contentType: "image/jpeg" } as const;
    await app.transport.putAsset(shot, new Uint8Array([0xff, 0xd8, 0xff, 0xd9]), "p");

    await act(async () => app.transport.apply({ questions: { [ID]: AUTOMATED } }));

    await waitFor(() => expect(within(card()).getByRole("status").textContent).toBe("Automated QA done · check each verdict, then send"));
    const results = [...card().querySelectorAll<HTMLElement>("[data-part=qa-automated]")];
    expect(results.map((result) => result.dataset["verdict"])).toEqual(["passed", "failed", "passed", "blocked", "passed"]);
    expect(results[1]?.textContent).toContain("Automated · failedruns.csv held 42 rows; the filtered list showed 7.");
    expect(results[3]?.textContent).toContain("Automated · could not run");
    // The screenshot is the asset's thumbnail, which opens the image viewer.
    await waitFor(() => expect(within(results[0]!).getByRole("button", { name: "View QA1.jpg" })).toBeTruthy());
    // Passed and failed are marked; the test that could not run is the one open for the user.
    expect(card().textContent).toContain("4 of 5 tested3 pass1 fail");
    expect(openTest().textContent).toContain("QA4");
    // The evidence of a failed test is its note, shown once.
    const second = within(card()).getByRole("button", { name: /^QA2/ });
    expect(second.textContent).not.toContain("runs.csv held 42 rows");

    // The user changes QA1 to a Fail with a note of their own, marks QA4, and sends.
    await act(async () => fireEvent.click(within(card()).getByRole("button", { name: /^QA1/ })));
    await act(async () => fireEvent.click(mark("Fail")));
    await userEvent.type(within(openTest()).getByRole("textbox", { name: "What went wrong in QA1" }), "Cut on the right.");
    await act(async () => fireEvent.click(within(openTest()).getByRole("button", { name: "Next" })));
    await act(async () => fireEvent.click(mark("Pass")));
    await act(async () => fireEvent.click(sendResults()));

    await waitFor(() => expect(answers(app)).toHaveLength(1));
    expect(answers(app)[0]).toMatchObject({
      question: ID,
      answer: "QA1 FAIL: Cut on the right.\nQA2 FAIL: runs.csv held 42 rows; the filtered list showed 7.\nQA3 PASS\nQA4 PASS\nQA5 PASS",
    });
  });
});

/**
 * Issue #139: a test the author marked `by: "person"` is one the automated run skips. The card says "By hand" on it from
 * the start, shut and open; a card whose every test a person runs has no run to ask.
 */
describe("tests a person runs (issue #139)", () => {
  const sample = SAMPLES.qa as Extract<Question, { kind: "qa" }>;
  const withBy = (ids: readonly string[]) =>
    ({ ...sample, askedAt: SAMPLES.batch.lastWake, tests: sample.tests.map((test) => (ids.includes(test.id) ? { ...test, by: "person" } : test)) }) as Question;

  test("a test a person runs says By hand, shut and open, and the run stays for the rest", async () => {
    mountApp({ fixture: seedWith({ questions: { [ID]: withBy(["QA1", "QA3"]) } }) });
    await screen.findByTestId(`question-${ID}`);

    expect(openTest().textContent).toContain("A1 · admin · By hand");
    await act(async () => fireEvent.click(mark("Pass")));
    const first = within(card()).getByRole("button", { name: /^QA1/ });
    expect(first.querySelector("[data-part=qa-by]")?.textContent).toBe("By hand");
    const second = within(card()).getByRole("button", { name: /^QA3/ });
    expect(second.querySelector("[data-part=qa-by]")?.textContent).toBe("By hand");
    expect(card().querySelectorAll("[data-part=qa-by]")).toHaveLength(2);
    expect(runButton().disabled).toBe(false);
  });

  test("a card whose every test a person runs has no automated run to ask", async () => {
    mountApp({ fixture: seedWith({ questions: { [ID]: withBy(sample.tests.map((test) => test.id)) } }) });
    await screen.findByTestId(`question-${ID}`);

    expect(runButton().disabled).toBe(true);
    expect(mark("Pass").disabled).toBe(false);
  });
});

describe("the QA readiness check (issue #84)", () => {
  const LONG_AGO = new Date(FIXED_NOW - 60 * 60_000).toISOString();
  const JUST_NOW = new Date(FIXED_NOW - 5_000).toISOString();
  const withReady = (ready: unknown) => seedWith({ questions: { [ID]: { ...SAMPLES.qa, askedAt: SAMPLES.batch.lastWake, ready } as Question } });

  function readyLine(): HTMLElement {
    const line = card().querySelector<HTMLElement>('[data-part="qa-ready"]');
    if (!line) {
      throw new Error("no readiness line");
    }
    return line;
  }

  test("a card with no check shows no readiness line and sends no check", async () => {
    const app = mountApp({ fixture: WITH_QA });
    await screen.findByTestId(`question-${ID}`);

    expect(card().querySelector('[data-part="qa-ready"]')).toBeNull();
    expect(commands(app)).toEqual([]);
  });

  test("a server that answers 500 behind the sign-in shows not ready, with Restart the QA server", async () => {
    const app = mountApp({ fixture: withReady({ kind: "notReady", at: LONG_AGO, reason: "500 on /api/me" }) });
    await screen.findByTestId(`question-${ID}`);

    expect(readyLine().textContent).toBe("QA server not ready · 500 on /api/me");
    expect(readyLine().getAttribute("data-state")).toBe("notReady");
    // Opening the card checks again: the last check is old.
    await waitFor(() => expect(commands(app).map((doc) => doc.type)).toEqual(["checkQaServer"]));

    await act(async () => fireEvent.click(within(card()).getByRole("button", { name: "Restart the QA server" })));

    await waitFor(() => expect(commands(app).map((doc) => doc.type)).toEqual(["checkQaServer", "restartQaServer"]));
    expect(commands(app)[1]).toMatchObject({ item: "acme-demo-101" });
    expect(answers(app)).toEqual([]);
  });

  test("an expired session says so with the step for a new one, not as a failed test", async () => {
    mountApp({ fixture: withReady({ kind: "sessionExpired", at: LONG_AGO, file: ".auth/admin.json", renew: "npm run auth:save" }) });
    await screen.findByTestId(`question-${ID}`);

    expect(readyLine().textContent).toBe("QA session expired · .auth/admin.json · make a new one: npm run auth:save");
    expect(within(card()).getByRole("button", { name: "Make a new session" })).toBeTruthy();
    expect(card().textContent).toContain("0 of 5 tested");
    expect(card().textContent).not.toMatch(/\d fail/);
  });

  test("while a check runs, the card does not check again and has no restart", async () => {
    const app = mountApp({ fixture: withReady({ kind: "checking", at: JUST_NOW }) });
    await screen.findByTestId(`question-${ID}`);

    expect(readyLine().textContent).toBe("Checking the QA server");
    expect(within(card()).queryByRole("button", { name: "Restart the QA server" })).toBeNull();
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(commands(app)).toEqual([]);
  });

  test("a ready server says so and is not checked again within 30 s", async () => {
    const app = mountApp({ fixture: withReady({ kind: "ready", at: JUST_NOW, status: 200 }) });
    await screen.findByTestId(`question-${ID}`);

    expect(readyLine().textContent).toBe("QA server ready");
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(commands(app)).toEqual([]);
  });
});

describe("the QA plan's mode (issue #85)", () => {
  const WHY = "The rate limit runs only in a production build.";
  const withServe = (serve: unknown) => seedWith({ questions: { [ID]: { ...SAMPLES.qa, askedAt: SAMPLES.batch.lastWake, serve } as Question } });

  function serveLine(): HTMLElement {
    const line = card().querySelector<HTMLElement>('[data-part="qa-serve"]');
    if (!line) {
      throw new Error("no serve line");
    }
    return line;
  }

  test("the card names the mode and the reason", async () => {
    mountApp({ fixture: withServe({ mode: "preview", instances: 2, why: WHY, state: { kind: "served", at: SAMPLES.batch.lastWake } }) });
    await screen.findByTestId(`question-${ID}`);

    expect(serveLine().textContent).toContain(`production preview, 2 instances: ${WHY}`);
    expect(card().querySelector('[data-part="qa-serve-note"]')).toBeNull();
  });

  test("a missing production preview says so before the first test", async () => {
    mountApp({ fixture: withServe({ mode: "preview", instances: 1, why: WHY, state: { kind: "missing" } }) });
    await screen.findByTestId(`question-${ID}`);

    const note = card().querySelector<HTMLElement>('[data-part="qa-serve-note"]');
    expect(note?.textContent).toBe(
      "This plan needs a production preview, and the Setup has no production preview command. Serve a production build by hand before the first test, or add Production preview in Settings › Repositories › Setup.",
    );
    expect(note?.compareDocumentPosition(openTest()) ?? 0).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  });

  test("a preview being served asks to wait before the first test", async () => {
    mountApp({ fixture: withServe({ mode: "preview", instances: 1, why: WHY, state: { kind: "serving", at: SAMPLES.batch.lastWake } }) });
    await screen.findByTestId(`question-${ID}`);

    expect(card().querySelector('[data-part="qa-serve-note"]')?.textContent).toBe("Jarvis is serving the production preview: wait for it before the first test.");
  });

  test("a card with no mode is as before", async () => {
    mountApp({ fixture: WITH_QA });
    await screen.findByTestId(`question-${ID}`);

    expect(card().querySelector('[data-part="qa-serve"]')).toBeNull();
  });
});

describe("the QA decision (issue #77)", () => {
  const FULL = { ...SAMPLES.qa, askedAt: SAMPLES.batch.lastWake, qaDecision: "Full QA: a UI file changed: src/pages/SignIn.tsx" } as Question;

  test("the card shows the decision and its reason", async () => {
    mountApp({ fixture: seedWith({ questions: { [ID]: FULL } }) });
    await screen.findByTestId(`question-${ID}`);

    expect(card().querySelector('[data-part="qa-decision"]')?.textContent).toBe("Full QA: a UI file changed: src/pages/SignIn.tsx");
  });

  test("a card the QA author decided shows no decision and no Skip QA", async () => {
    mountApp({ fixture: WITH_QA });
    await screen.findByTestId(`question-${ID}`);

    expect(card().querySelector('[data-part="qa-decision"]')).toBeNull();
    expect(within(card()).queryByRole("button", { name: "Skip QA" })).toBeNull();
  });

  test("Skip QA answers the card with Skip QA, no test marked", async () => {
    const app = mountApp({ fixture: seedWith({ questions: { [ID]: FULL } }) });
    await screen.findByTestId(`question-${ID}`);
    const skip = within(card()).getByRole("button", { name: "Skip QA" });
    expect(skip.id).toBe(`qa-skip-${ID}`);

    await act(async () => fireEvent.click(skip));

    await waitFor(() => expect(answers(app)).toHaveLength(1));
    expect(answers(app)[0]).toMatchObject({ question: ID, answer: "Skip QA" });
  });
});
