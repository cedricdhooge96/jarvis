import { render, screen } from "@testing-library/react";
import { page } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { Button } from "./Button";
import { Pane } from "./Pane";
import { StateChip } from "./StateChip";

afterEach(unmountAll);

test("Pane.Log is a named list the keyboard can scroll", () => {
  render(
    <Pane.Log aria-label="History">
      <li>Started</li>
    </Pane.Log>,
  );
  const log = screen.getByRole("list", { name: "History" });
  expect(log.localName).toBe("ol");
  expect(log.tabIndex).toBe(0);
});

test("Pane.LogLine is board 6.2's history row: a rule above, the time as a mono label, the mark, the words in the body face, even gaps", () => {
  render(
    <Pane.Log aria-label="History">
      <Pane.LogLine time="10:42" mark="ok" word="done">
        merged PR #120
      </Pane.LogLine>
      <Pane.LogLine time="10:43" mark={null}>
        worker gh-98 started
      </Pane.LogLine>
    </Pane.Log>,
  );
  const [first, second] = screen.getAllByRole("listitem");
  const row = getComputedStyle(first!);
  const time = first!.querySelector("time")!;
  const mark = first!.querySelector<HTMLElement>("[data-mark]")!;
  const words = first!.querySelector<HTMLElement>("[data-part=words]")!;

  expect([row.borderTopWidth, row.borderTopStyle, row.borderTopColor, row.display, getComputedStyle(first!.parentElement!).columnGap]).toEqual(["1px", "solid", "rgb(30, 58, 82)", "grid", "10px"]);
  expect([time.getBoundingClientRect().width, getComputedStyle(time).fontFamily.includes("Share Tech Mono"), getComputedStyle(time).color]).toEqual([
    44,
    true,
    "rgb(143, 166, 186)",
  ]);
  expect([mark.textContent, getComputedStyle(mark).color]).toEqual(["✓done", "rgb(91, 227, 154)"]);
  expect([getComputedStyle(words).fontFamily.includes("Share Tech Mono"), getComputedStyle(words).fontSize]).toEqual([false, "12px"]);
  // Even gaps: time to mark as mark to words.
  expect(mark.getBoundingClientRect().left - time.getBoundingClientRect().right).toBe(words.getBoundingClientRect().left - mark.getBoundingClientRect().right);
  // The words line up with or without a mark, and the text keeps a space between its parts.
  expect(second!.querySelector<HTMLElement>("[data-part=words]")!.getBoundingClientRect().left).toBe(words.getBoundingClientRect().left);
  expect(second!.textContent).toBe("10:43  worker gh-98 started");
});

test("Pane.LogLine's words start at one x position whatever the time reads: a clock, a weekday, a date (issue #135)", () => {
  render(
    <Pane.Log aria-label="History">
      <Pane.LogLine time="Oct 21 15:10" mark="ok" word="done">
        QA plan: 7 tests, round 1
      </Pane.LogLine>
      <Pane.LogLine time="Wed 23:42" mark={null}>
        QA plan: 7 tests, round 1
      </Pane.LogLine>
      <Pane.LogLine time="10:19" mark={null} after={<StateChip tone="working">sending</StateChip>}>
        automated QA asked
      </Pane.LogLine>
      <Pane.LogLine time="10:20" mark="bad" word="failed">
        automated QA failed
      </Pane.LogLine>
    </Pane.Log>,
  );
  const rows = screen.getAllByRole("listitem");
  const left = (row: HTMLElement, part: string) => row.querySelector<HTMLElement>(part)!.getBoundingClientRect().left;

  // The words, and the mark before them, line up in every row; a row's chip does not move them.
  expect(new Set(rows.map((row) => left(row, "[data-part=words]"))).size).toBe(1);
  expect(new Set(rows.map((row) => row.querySelector("time")!.nextElementSibling!.getBoundingClientRect().left)).size).toBe(1);
  // The column is as wide as the widest time, and never narrower than the board's 44px.
  const widest = Math.max(...rows.map((row) => row.querySelector("time")!.getBoundingClientRect().width));
  expect(widest).toBeGreaterThan(44);
  expect(rows[0]!.querySelector("time")!.nextElementSibling!.getBoundingClientRect().left - rows[0]!.getBoundingClientRect().left).toBeCloseTo(widest + 10, 0);
});

test("Pane.LogLine's after never wraps inside its word: a long message's state chip stays one line at its end (issue #38)", async () => {
  const long = "please also check the import of the second list and the empty state, then push the fix ".repeat(3);
  // An ancestor that lets words break anywhere (as Card's text does) is what let the chip break inside its word.
  render(
    <div style={{ overflowWrap: "anywhere" }}>
      <Pane.Log aria-label="History">
        <Pane.LogLine time="10:44" mark={null} after={<StateChip tone="working">sending</StateChip>}>
          {long}
        </Pane.LogLine>
      </Pane.Log>
    </div>,
  );
  const chip = screen.getByText("sending");
  const words = screen.getByRole("listitem").querySelector<HTMLElement>("[data-part=words]")!;
  for (const size of [DESKTOP_WINDOW, [375, 812] as const]) {
    await atWindow(size, () => {
      const lineHeight = parseFloat(getComputedStyle(chip).lineHeight);
      // One line: the word is never broken into "se / nd / in / g".
      expect(chip.getBoundingClientRect().height).toBeLessThan(lineHeight * 1.5);
      // The words take the rest of the line and wrap there.
      expect(words.getBoundingClientRect().height).toBeGreaterThan(lineHeight * 1.5);
      expect(chip.getBoundingClientRect().left).toBeGreaterThanOrEqual(words.getBoundingClientRect().right);
    });
  }
});

test("Pane is a labelled section that can hold the focus home", () => {
  render(
    <Pane aria-label="Issue" tabIndex={-1} data-focus-home>
      <Pane.Label>ISSUE</Pane.Label>
      <p>Fix the flaky upload test.</p>
    </Pane>,
  );
  const pane = screen.getByRole("region", { name: "Issue" });
  expect(pane.localName).toBe("section");
  expect(pane.hasAttribute("data-focus-home")).toBe(true);
  expect(pane.textContent).toContain("ISSUE");
  // Out of the tab order, yet it takes the focus when a control inside it turns off.
  expect(pane.tabIndex).toBe(-1);
  pane.focus();
  expect(document.activeElement).toBe(pane);

  // @ts-expect-error -- a section pane needs its name.
  void (<Pane>unnamed</Pane>);
});

test("Pane as a div is the same panel without a landmark", () => {
  render(
    <Pane as="div" data-testid="box">
      <Pane.Label>REQUEST</Pane.Label>
    </Pane>,
  );
  expect(screen.getByTestId("box").localName).toBe("div");
  expect(screen.queryByRole("region")).toBeNull();
});

test("Pane as a pre is the same panel holding log lines as they are, scrolled past twelve lines", () => {
  render(
    <Pane as="pre" data-testid="log">
      {"line one\nline two"}
    </Pane>,
  );
  const log = screen.getByTestId("log");
  expect(log.localName).toBe("pre");
  expect(log.textContent).toBe("line one\nline two");
  const style = getComputedStyle(log);
  expect(style.whiteSpace).toBe("pre-wrap");
  expect(style.fontFamily).toContain("Share Tech Mono");
  expect(style.borderTopWidth).toBe("1px");
  expect(style.overflowY).toBe("auto");
  expect(screen.queryByRole("region")).toBeNull();
});

test("Pane.Actions is the panel's row of buttons under a rule", () => {
  render(
    <Pane aria-label="Request">
      <Pane.Actions data-testid="actions">
        <span>Withdraw</span>
      </Pane.Actions>
    </Pane>,
  );
  const actions = screen.getByTestId("actions");
  const style = getComputedStyle(actions);
  expect(actions.localName).toBe("div");
  expect([style.borderTopWidth, style.borderTopColor, style.paddingTop, style.gap]).toEqual(["1px", "rgb(30, 58, 82)", "8px", "8px"]);
});

test("Pane.Status is the panel's state word and why, in its tone", () => {
  render(
    <Pane aria-label="Request">
      <Pane.Status tone="danger" word="REJECTED" detail="No clone of acme/other" />
      <Pane.Status tone="muted" word="PENDING" detail="waits for Jarvis" />
      <Pane.Status tone="muted" word="PENDING" />
    </Pane>,
  );
  const [rejected, pending, bare] = [...screen.getByRole("region").children] as HTMLElement[];
  expect(rejected?.localName).toBe("p");
  expect(rejected?.firstElementChild?.textContent).toBe("REJECTED");
  expect(rejected?.textContent).toBe("REJECTED · No clone of acme/other");
  expect(pending?.textContent).toBe("PENDING · waits for Jarvis");
  expect(bare?.textContent).toBe("PENDING");
  const look = (line: HTMLElement | undefined) => getComputedStyle(line!);
  expect([look(rejected).color, look(pending).color]).toEqual(["rgb(255, 90, 102)", "rgb(143, 166, 186)"]);
  expect(look(rejected).fontFamily).toContain("Share Tech Mono");
  expect(getComputedStyle(rejected!.firstElementChild!).textTransform).toBe("uppercase");
});

test("Pane.Note is a 14px line of body text in its tone, hidden while it says nothing", () => {
  render(
    <Pane as="div" data-testid="box">
      <Pane.Note tone="attention" role="status" data-part="queued">
        Queued 09:20
      </Pane.Note>
      <Pane.Note tone="danger">Not an issue</Pane.Note>
      <Pane.Note tone="muted">Resolved when Jarvis starts.</Pane.Note>
      <Pane.Note tone="plain">{""}</Pane.Note>
    </Pane>,
  );
  const [queued, refused, muted, empty] = [...screen.getByTestId("box").children] as HTMLElement[];
  const look = (line: HTMLElement | undefined) => getComputedStyle(line!);
  expect([queued?.localName, queued?.getAttribute("role"), queued?.dataset["part"]]).toEqual(["p", "status", "queued"]);
  expect([look(queued).color, look(refused).color, look(muted).color]).toEqual(["rgb(242, 184, 75)", "rgb(255, 90, 102)", "rgb(143, 166, 186)"]);
  expect([look(queued).fontSize, look(muted).margin]).toEqual(["14px", "0px"]);
  expect(look(empty).display).toBe("none");
  expect(look(muted).display).toBe("block");
});

test("Pane as a form is the start screen's panel: on the panel colour, 20px in (14px on the phone), its column's width", async () => {
  let submitted = 0;
  render(
    <div className="flex w-[600px] flex-col items-start">
      <Pane
        as="form"
        data-action="start-run"
        onSubmit={(event) => {
          event.preventDefault();
          submitted += 1;
        }}
      >
        <button type="submit">Start run</button>
      </Pane>
    </div>,
  );
  const form = document.querySelector<HTMLFormElement>("[data-action=start-run]")!;
  const style = getComputedStyle(form);
  const size = [window.innerWidth, window.innerHeight] as const;
  try {
    await page.viewport(1440, 900);
    expect([form.localName, style.backgroundColor, style.padding, form.getBoundingClientRect().width]).toEqual(["form", "rgb(11, 22, 34)", "20px", 600]);
    await page.viewport(390, 844);
    expect(style.padding).toBe("14px");
  } finally {
    await page.viewport(...size);
  }
  screen.getByRole("button", { name: "Start run" }).click();
  expect(submitted).toBe(1);
});

test("Pane.List holds Pane.Rows: one item each, the row a pane without a landmark", () => {
  render(
    <Pane.List data-testid="rows">
      <Pane.Row data-host="This PC">
        <Pane.Label>This PC</Pane.Label>
      </Pane.Row>
      <Pane.Row data-host="globex">
        <Pane.Label>globex</Pane.Label>
      </Pane.Row>
    </Pane.List>,
  );
  const list = screen.getByTestId("rows");
  expect(list.localName).toBe("ul");
  expect([...list.children].map((item) => [item.localName, item.firstElementChild?.localName, (item.firstElementChild as HTMLElement).dataset["host"]])).toEqual([
    ["li", "div", "This PC"],
    ["li", "div", "globex"],
  ]);
  expect(screen.queryByRole("region")).toBeNull();
});

// Bounded resources: board 0.1's "What holds work now" rows, the Item's own line under its title (`.ev`, 12.5px muted).
test("a small Pane.Note is 12px on a desktop and 14px on a phone, board 0.1's .ev under a title", async () => {
  render(
    <>
      <Pane.Note tone="muted">normal</Pane.Note>
      <Pane.Note tone="muted" size="small">
        waits for free disk on build-box
      </Pane.Note>
    </>,
  );
  const size = (text: string) => getComputedStyle(screen.getByText(text)).fontSize;
  await atWindow(DESKTOP_WINDOW, () => expect([size("waits for free disk on build-box"), size("normal")]).toEqual(["12px", "14px"]));
  await atWindow(PHONE_WINDOW, () => expect(size("waits for free disk on build-box")).toBe("14px"));
});

test("Pane.Note's success tone is the success colour, apart from the plain one", () => {
  render(
    <>
      <Pane.Note tone="plain">plain</Pane.Note>
      <Pane.Note tone="success">reach · ok</Pane.Note>
    </>,
  );
  expect(getComputedStyle(screen.getByText("reach · ok")).color).not.toBe(getComputedStyle(screen.getByText("plain")).color);
});

test("Pane.List in two columns puts its rows side by side on a desktop, one under another on the phone", async () => {
  render(
    <Pane.List columns="two">
      <li>reach · ok</li>
      <li>platform · ok</li>
    </Pane.List>,
  );
  const [first, second] = [screen.getByText("reach · ok"), screen.getByText("platform · ok")];
  await atWindow(DESKTOP_WINDOW, () => expect(second.getBoundingClientRect().top).toBe(first.getBoundingClientRect().top));
  await atWindow(PHONE_WINDOW, () => expect(second.getBoundingClientRect().top).toBeGreaterThan(first.getBoundingClientRect().top));
});

// Issue #60: Settings' machine cards sit two side by side on a wide window, never three (the maintainer, 2026-12-02),
// one under another at 1440 and on a phone.
test("Pane.List fit lays its items two side by side in 2200px, never three, one in 1100px and on the phone", async () => {
  render(
    <div style={{ width: 2200 }} data-testid="box">
      <Pane.List columns="fit">
        <li>This machine</li>
        <li style={{ height: 400 }}>Ubuntu</li>
        <li>build-box</li>
      </Pane.List>
    </div>,
  );
  const items = ["This machine", "Ubuntu", "build-box"].map((name) => screen.getByText(name));
  const tops = items.map((item) => Math.round(item.getBoundingClientRect().top));
  expect(tops[1]).toBe(tops[0]);
  expect(tops[2]).toBeGreaterThan(tops[0]!);
  // Each item keeps its own height.
  expect(items[0]!.getBoundingClientRect().height).toBeLessThan(100);
  screen.getByTestId("box").style.width = "1100px";
  expect(items[1]!.getBoundingClientRect().top).toBeGreaterThan(items[0]!.getBoundingClientRect().bottom);
  screen.getByTestId("box").style.width = "";
  await atWindow(PHONE_WINDOW, () => expect(items[1]!.getBoundingClientRect().top).toBeGreaterThan(items[0]!.getBoundingClientRect().bottom));
});

test("on a phone Pane.Actions keeps each label on one line: a long button takes the room, the next wraps (parity M3)", async () => {
  render(
    <div style={{ width: 330 }}>
      <Pane aria-label="Item">
        <Pane.Actions data-testid="actions">
          <Button size="compact">Message the agent</Button>
          <Button size="compact" variant="dim">
            Retry
          </Button>
          <Button size="compact" variant="dim">
            Skip
          </Button>
          <Button size="compact" variant="danger">
            Stop the agent
          </Button>
        </Pane.Actions>
      </Pane>
    </div>,
  );
  await atWindow(PHONE_WINDOW, () => {
    for (const button of screen.getAllByRole("button")) {
      const lineHeight = Number.parseFloat(getComputedStyle(button).lineHeight) || 20;
      const words = button.firstChild!;
      const range = document.createRange();
      range.selectNodeContents(words);
      expect(range.getClientRects().length, `${button.textContent} on one line`).toBe(1);
      expect(range.getBoundingClientRect().height).toBeLessThan(lineHeight * 1.5);
      expect(button.getBoundingClientRect().height, `${button.textContent} a touch target`).toBeGreaterThanOrEqual(44);
    }
  });
});

test("Pane.Head is board 3.7's .top: its label and its aside in the accent's mono capitals, spread across the line", () => {
  render(
    <Pane as="div">
      <Pane.Head label="Preview · nothing runs" aside="flow: Feature" data-part="head" />
      <Pane.Title>#102 Add CSV export</Pane.Title>
    </Pane>,
  );
  const head = document.querySelector<HTMLElement>("[data-part=head]")!;
  expect([...head.children].map((part) => part.textContent)).toEqual(["Preview · nothing runs", "flow: Feature"]);
  expect([getComputedStyle(head).display, getComputedStyle(head).justifyContent, getComputedStyle(head).flexWrap]).toEqual(["flex", "space-between", "wrap"]);
  expect(getComputedStyle(head.firstElementChild!).color).toBe("rgb(79, 216, 255)");
  // Pane.Title: the panel's h3, the body face, bold.
  const title = screen.getByRole("heading", { level: 3 });
  expect([title.textContent, getComputedStyle(title).fontWeight]).toEqual(["#102 Add CSV export", "600"]);
});

test("Pane.Actions' step look puts its buttons at the line's end with no rule (parity N3)", () => {
  render(
    <div style={{ width: "600px" }}>
      <Pane.Actions look="step" data-testid="step">
        <button type="button">Continue</button>
      </Pane.Actions>
    </div>,
  );
  const row = screen.getByTestId("step");
  expect([getComputedStyle(row).justifyContent, getComputedStyle(row).borderTopWidth]).toEqual(["flex-end", "0px"]);
});
