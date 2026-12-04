import { render, screen, within } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { QaTest } from "./QaTest";

afterEach(unmountAll);

test("QaTest shuts each test to a line and opens one with its steps, the expected result, and Pass and Fail", () => {
  render(
    <QaTest>
      <QaTest.Shut testId="QA1" title="Export sits above the table" verdict="pass" note={null} />
      <QaTest.Shut testId="QA2" title="runs.csv holds the visible rows" verdict="fail" note="All 240 runs." />
      <QaTest.Open testId="QA3" title="Columns keep the table's order" meta="A3 · admin" steps={["Press Export.", "Open runs.csv."]} expected="One header row.">
        <QaTest.Verdicts>
          <QaTest.Verdict verdict="pass" pressed={false} />
          <QaTest.Verdict verdict="fail" pressed />
        </QaTest.Verdicts>
      </QaTest.Open>
      <QaTest.Shut testId="QA4" title="No rows" verdict={null} note={null} />
    </QaTest>,
  );
  const list = screen.getByRole("list", { name: "Tests" });
  const [first, second, open, last] = within(list).getAllByRole("listitem").filter((item) => item.parentElement === list);
  const shut = within(first as HTMLElement).getByRole("button");
  expect(shut.getAttribute("type")).toBe("button");
  expect(shut.getAttribute("aria-expanded")).toBe("false");
  expect(shut.textContent).toBe("QA1Export sits above the tablePass");
  // `.qa-row` sets `font: inherit`: the body's family and 1.5 leading, at 14px (Ruling 5d).
  const look = getComputedStyle(shut);
  expect([look.fontSize, look.lineHeight, look.minHeight]).toEqual(["14px", `${14 * 1.5}px`, "44px"]);
  expect(look.borderTopColor).toBe("rgb(31, 90, 62)");
  expect(within(second as HTMLElement).getByRole("button").textContent).toBe("QA2runs.csv holds the visible rowsAll 240 runs.Fail");
  expect(within(last as HTMLElement).getByRole("button").textContent).toBe("QA4No rowsOpen");

  expect(open?.getAttribute("aria-current")).toBe("step");
  // The open test is in the QA colour, a QA plan's own (improvements item 1), no longer a Question's gold.
  expect(getComputedStyle(open as HTMLElement).borderTopColor).toBe("rgb(255, 140, 66)");
  expect(getComputedStyle(within(open as HTMLElement).getByText("QA3")).color).toBe("rgb(255, 140, 66)");
  expect(open?.textContent).toContain("Columns keep the table's orderA3 · admin");
  expect(within(open as HTMLElement).getAllByRole("listitem").map((step) => step.textContent)).toEqual(["Press Export.", "Open runs.csv."]);
  expect(open?.textContent).toContain("ExpectedOne header row.");
  const pass = within(open as HTMLElement).getByRole("button", { name: "Pass" });
  const fail = within(open as HTMLElement).getByRole("button", { name: "Fail" });
  expect([pass.getAttribute("aria-pressed"), fail.getAttribute("aria-pressed")]).toEqual(["false", "true"]);
  // Pressed is filled: `.qa-v.fail.on`.
  expect(getComputedStyle(fail).backgroundColor).toBe("rgb(255, 90, 102)");
  expect(getComputedStyle(pass).color).toBe("rgb(91, 227, 154)");
});

test("QaTest.Result shows a test of an answered plan whole: its steps, the expected result and its verdict, nothing to press", () => {
  render(
    <QaTest>
      <QaTest.Result testId="QA1" title="Export sits above the table" meta="A1 · admin" steps={["Open /runs."]} expected="An Export button." verdict="pass" note={null} />
      <QaTest.Result testId="QA2" title="runs.csv holds the visible rows" meta="" steps={["Filter.", "Press Export."]} expected="One row per run." verdict="fail" note={"All 240 runs.\nThe filter is lost."} />
      <QaTest.Result testId="QA3" title="Columns keep the table's order" meta="" steps={[]} expected="" verdict={null} note={null} />
    </QaTest>,
  );
  const list = screen.getByRole("list", { name: "Tests" });
  const [passed, failed, unmarked] = within(list).getAllByRole("listitem").filter((item) => item.parentElement === list) as HTMLElement[];

  expect(list.querySelector("button")).toBeNull();
  expect(list.querySelector('[aria-current]')).toBeNull();
  expect(passed?.textContent).toBe("QA1Export sits above the tableA1 · adminPassOpen /runs.ExpectedAn Export button.");
  expect(getComputedStyle(passed as HTMLElement).borderTopColor).toBe("rgb(31, 90, 62)");
  expect(within(failed as HTMLElement).getAllByRole("listitem").map((step) => step.textContent)).toEqual(["Filter.", "Press Export."]);
  const note = within(failed as HTMLElement).getByText(/All 240 runs\./);
  expect(note.textContent).toBe("All 240 runs.\nThe filter is lost.");
  expect(getComputedStyle(note).whiteSpace).toBe("pre-line");
  expect(getComputedStyle(failed as HTMLElement).borderTopColor).toBe("rgb(255, 90, 102)");
  expect(unmarked?.textContent).toBe("QA3Columns keep the table's orderNot tested");
});

// Issue #82: Not testable is a third verdict, in the muted tone (nobody acts on it), and a note shows under any
// verdict's title: muted on a pass and a Not testable, red on a fail.
test("QaTest has a third verdict, Not testable, and shows a note under any verdict", () => {
  render(
    <QaTest>
      <QaTest.Shut testId="QA1" title="Export sits above the table" verdict="pass" note="Only on Chrome." />
      <QaTest.Shut testId="QA2" title="runs.csv holds the visible rows" verdict="untestable" note="Needs a second account." />
      <QaTest.Open testId="QA3" title="Columns keep the table's order" meta="" steps={[]} expected="">
        <QaTest.Verdicts>
          <QaTest.Verdict verdict="pass" pressed={false} />
          <QaTest.Verdict verdict="fail" pressed={false} />
          <QaTest.Verdict verdict="untestable" pressed />
        </QaTest.Verdicts>
      </QaTest.Open>
      <QaTest.Result testId="QA4" title="No rows" meta="" steps={[]} expected="" verdict="untestable" note="Unit tests only." />
    </QaTest>,
  );
  const list = screen.getByRole("list", { name: "Tests" });
  const [passed, untestable, open, result] = within(list).getAllByRole("listitem").filter((item) => item.parentElement === list) as HTMLElement[];

  expect(within(passed as HTMLElement).getByRole("button").textContent).toBe("QA1Export sits above the tableOnly on Chrome.Pass");
  expect(getComputedStyle(within(passed as HTMLElement).getByText("Only on Chrome.")).color).toBe("rgb(143, 166, 186)");
  expect(within(untestable as HTMLElement).getByRole("button").textContent).toBe("QA2runs.csv holds the visible rowsNeeds a second account.Not testable");
  expect(getComputedStyle(within(untestable as HTMLElement).getByRole("button")).borderTopColor).toBe("rgb(143, 166, 186)");
  const button = within(open as HTMLElement).getByRole("button", { name: "Not testable" });
  expect(button.getAttribute("aria-pressed")).toBe("true");
  expect(getComputedStyle(button).backgroundColor).toBe("rgb(143, 166, 186)");
  // Pass and Fail side by side as on board 5.12; Not testable takes the whole row under them, so its words never break.
  const pass = within(open as HTMLElement).getByRole("button", { name: "Pass" }).getBoundingClientRect();
  const fail = within(open as HTMLElement).getByRole("button", { name: "Fail" }).getBoundingClientRect();
  expect(pass.top).toBe(fail.top);
  expect(button.getBoundingClientRect().top).toBeGreaterThan(pass.bottom);
  expect(Math.round(button.getBoundingClientRect().width)).toBe(Math.round(fail.right - pass.left));
  expect(result?.textContent).toBe("QA4No rowsNot testableUnit tests only.");
});

/**
 * Where an element's first line of text sits: a zero-size inline block put before its text sits on that line's
 * baseline, so its bottom is the baseline (as `FactList.test.tsx` reads it). The id and the title differ in face
 * and size, so their tops never say whether they share a line.
 */
function firstBaseline(element: Element): number {
  const marker = document.createElement("span");
  marker.style.cssText = "display:inline-block;width:0;height:0";
  element.prepend(marker);
  const baseline = marker.getBoundingClientRect().bottom;
  marker.remove();
  return baseline;
}

const left = (element: Element) => element.getBoundingClientRect().left;

/** The status ring's middle sits on the title's first line, at the middle of its lower-case letters. */
function ringOnTheLine(ring: Element, title: Element) {
  const box = ring.getBoundingClientRect();
  const xMiddle = firstBaseline(title) - Number.parseFloat(getComputedStyle(title).fontSize) / 4;
  expect(Math.abs((box.top + box.bottom) / 2 - xMiddle)).toBeLessThanOrEqual(2);
}

// A failed test's note keeps its line breaks on its folded row as on an answered one, and a long URL in it wraps
// inside the row on a phone instead of running past its edge.
test("QaTest keeps a fail note's line breaks and wraps a long URL inside its row on a phone", async () => {
  const url = "https://example.test/runs/export?filter=failed&columns=id,name,started,finished,duration,status";
  const note = `The rows are not filtered.\n${url}`;
  render(
    <QaTest>
      <QaTest.Shut testId="QA1" title="runs.csv holds the visible rows" verdict="fail" note={note} />
      <QaTest.Result testId="QA2" title="Columns keep the table's order" meta="" steps={[]} expected="" verdict="fail" note={note} />
    </QaTest>,
  );
  await atWindow(PHONE_WINDOW, () => {
    for (const row of screen.getAllByRole("listitem")) {
      const text = within(row).getByText((_content, element) => element?.textContent === note && element.children.length === 0);
      const { right } = row.getBoundingClientRect();
      expect(getComputedStyle(text).whiteSpace, row.textContent ?? "").toBe("pre-line");
      expect(text.getBoundingClientRect().right).toBeLessThanOrEqual(right);
      expect(text.scrollWidth).toBeLessThanOrEqual(text.clientWidth);
    }
  });
});

// Improvements item 2: a QA row is laid out on one grid. Its ring, its id and its title share one line, and what an
// open test holds (its steps, the expected result, Pass and Fail, a failed test's note) starts at the title's left edge.
test.each([
  ["desktop", DESKTOP_WINDOW],
  ["phone", PHONE_WINDOW],
] as const)("QaTest rows share one grid on a %s: ring, id and title on one line, the open test's parts under the title", async (_size, size) => {
  render(
    <QaTest>
      <QaTest.Shut testId="QA1" title="Export sits above the table" verdict="pass" note={null} />
      <QaTest.Open testId="QA2" title="runs.csv holds the visible rows" meta="A2 · admin" steps={["Filter the runs.", "Press Export."]} expected="One row per visible run.">
        <QaTest.Verdicts>
          <QaTest.Verdict verdict="pass" pressed={false} />
          <QaTest.Verdict verdict="fail" pressed />
        </QaTest.Verdicts>
        <p>The note of a failed test</p>
      </QaTest.Open>
      <QaTest.Result testId="QA3" title="Columns keep the table's order" meta="" steps={["Open runs.csv."]} expected="The table's order." verdict="fail" note="Swapped." />
    </QaTest>,
  );
  await atWindow(size, () => {
    const list = screen.getByRole("list", { name: "Tests" });
    const [shut, open, result] = within(list).getAllByRole("listitem").filter((item) => item.parentElement === list) as HTMLElement[];
    const shutTitle = within(shut as HTMLElement).getByText("Export sits above the table");
    const openTitle = within(open as HTMLElement).getByText("runs.csv holds the visible rows");
    const resultTitle = within(result as HTMLElement).getByText("Columns keep the table's order");

    for (const [row, id, title] of [
      [shut, "QA1", shutTitle],
      [open, "QA2", openTitle],
      [result, "QA3", resultTitle],
    ] as const) {
      expect(Math.abs(firstBaseline(within(row as HTMLElement).getByText(id)) - firstBaseline(title)), id).toBeLessThanOrEqual(1);
      ringOnTheLine((row as HTMLElement).querySelector("[aria-hidden='true']") as Element, title);
    }

    // One left edge: the title's, in every row, and under it each part of the open test and of an answered one.
    // A step is measured by its `li` box, which cannot see its number: the numbers hang outside it, in the id
    // column (Ruling I-9), so this loop checks the step's text edge, not where its number sits.
    const edge = left(openTitle);
    expect(Math.abs(left(shutTitle) - edge)).toBeLessThanOrEqual(1);
    expect(Math.abs(left(resultTitle) - edge)).toBeLessThanOrEqual(1);
    for (const part of [
      within(open as HTMLElement).getByText("Filter the runs."),
      within(open as HTMLElement).getByText("Expected").parentElement as HTMLElement,
      within(open as HTMLElement).getByRole("button", { name: "Pass" }),
      within(open as HTMLElement).getByText("The note of a failed test"),
      within(result as HTMLElement).getByText("Open runs.csv."),
      within(result as HTMLElement).getByText("Expected").parentElement as HTMLElement,
      within(result as HTMLElement).getByText("Swapped."),
    ]) {
      expect(Math.abs(left(part) - edge), part.textContent ?? "").toBeLessThanOrEqual(1);
    }
    // Nothing sticks out sideways on the phone.
    expect(list.scrollWidth).toBeLessThanOrEqual(list.clientWidth);
  });
});

/** The WCAG contrast of two computed `rgb(…)` colours. */
function contrast(foreground: string, background: string): number {
  const luminance = (colour: string) => {
    const [r, g, b] = (colour.match(/\d+(\.\d+)?/g) ?? []).slice(0, 3).map((part) => {
      const channel = Number(part) / 255;
      return channel <= 0.03928 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
  };
  const [light, dark] = [luminance(foreground), luminance(background)].toSorted((a, b) => b - a);
  return (light! + 0.05) / (dark! + 0.05);
}

// The visual judge: only the open row was orange; the QA colour carries through the cell, the card
// frame and every QA row (item 1). A shut row's id takes it; its verdict keeps green or red.
test("a shut test's id is in the QA colour, readable on its row, and a marked one keeps its verdict's colour", () => {
  render(
    <QaTest>
      <QaTest.Shut testId="QA1" title="Export sits above the table" verdict="pass" note={null} />
      <QaTest.Shut testId="QA2" title="runs.csv holds the visible rows" verdict="fail" note={null} />
      <QaTest.Shut testId="QA3" title="No rows" verdict={null} note={null} />
    </QaTest>,
  );
  for (const id of ["QA1", "QA2", "QA3"]) {
    const shown = screen.getByText(id);
    const row = shown.closest("button")!;
    expect(getComputedStyle(shown).color, id).toBe("rgb(255, 140, 66)");
    expect(contrast(getComputedStyle(shown).color, getComputedStyle(row).backgroundColor), id).toBeGreaterThanOrEqual(4.5);
  }
  expect(getComputedStyle(screen.getByText("Pass")).color).toBe("rgb(91, 227, 154)");
  expect(getComputedStyle(screen.getByText("Fail")).color).toBe("rgb(255, 90, 102)");
});

test("QaTest.Automated shows a test's automated verdict in its tone, its evidence and its thumbnail, under a shut row outside its button", () => {
  render(
    <QaTest>
      <QaTest.Shut testId="QA1" title="Export sits above the table" verdict="pass" note={null}>
        <QaTest.Automated verdict="passed" evidence="Export is above the table.">
          <span data-testid="thumb">thumb</span>
        </QaTest.Automated>
      </QaTest.Shut>
      <QaTest.Shut testId="QA2" title="No rows" verdict={null} note={null}>
        <QaTest.Automated verdict="blocked" evidence="No filter had zero runs." />
      </QaTest.Shut>
    </QaTest>,
  );
  const [first, second] = [...document.querySelectorAll<HTMLElement>("[data-part=qa-automated]")];
  expect(first?.parentElement?.localName).toBe("li");
  expect(first?.closest("button")).toBeNull();
  expect(first?.textContent).toBe("Automated · passedExport is above the table.thumb");
  expect(first?.querySelector("span")?.classList.contains("text-success")).toBe(true);
  expect(first?.classList.contains("border-state-qa")).toBe(true);
  expect(second?.textContent).toBe("Automated · could not runNo filter had zero runs.");
  expect(second?.querySelector("span")?.classList.contains("text-fg-muted")).toBe(true);
});

test("QaTest.Run says where the card's automated run stands, as a status in its tone", () => {
  render(
    <>
      <QaTest.Run state="running" />
      <QaTest.Run state="failed" reason="no browser could be installed" />
      <QaTest.Run state="done" />
    </>,
  );
  const [running, failed, done] = screen.getAllByRole("status");
  expect(running?.textContent).toBe("Automated QA running");
  expect(running?.classList.contains("text-state-qa")).toBe(true);
  expect(failed?.textContent).toBe("Automated QA failed · no browser could be installed");
  expect(failed?.classList.contains("text-danger")).toBe(true);
  expect(done?.textContent).toBe("Automated QA done · check each verdict, then send");
});

test("QaTest.Shut names where a kept pass was given under its title, and QaTest.Why says why an open test runs again (issue #95)", () => {
  render(
    <QaTest>
      <QaTest.Shut testId="QA1" title="Export sits above the table" verdict="pass" note={null} kept="Kept from round 1 · 4f2c1ab" />
      <QaTest.Open testId="QA2" title="runs.csv holds the visible rows" meta="A2 · admin" steps={["Press Export."]} expected="One row per run.">
        <QaTest.Why>The fix changed which rows Export writes.</QaTest.Why>
      </QaTest.Open>
    </QaTest>,
  );
  const shut = screen.getByRole("button", { name: /^QA1/ });
  expect(shut.textContent).toBe("QA1Export sits above the tableKept from round 1 · 4f2c1abPass");
  expect(shut.querySelector("[data-part=qa-kept]")?.classList.contains("text-fg-muted")).toBe(true);
  const why = document.querySelector("[data-part=qa-why]");
  expect(why?.textContent).toBe("Why this testThe fix changed which rows Export writes.");
  expect(why?.closest("[aria-current=step]")).not.toBeNull();
});

test("QaTest.Shut names a test a person runs under its title, before a kept pass (issue #139)", () => {
  render(
    <QaTest>
      <QaTest.Shut testId="QA1" title="The CSP header is set" verdict={null} note={null} by="By hand" kept="Kept from round 1 · 4f2c1ab" />
    </QaTest>,
  );
  const shut = screen.getByRole("button", { name: /^QA1/ });
  expect(shut.textContent).toBe("QA1The CSP header is setBy handKept from round 1 · 4f2c1abOpen");
  expect(shut.querySelector("[data-part=qa-by]")?.classList.contains("text-fg-muted")).toBe(true);
});
