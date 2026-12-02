import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { FactList } from "./FactList";

afterEach(unmountAll);

test("FactList boxed is the QA card's env: terms and values in a bordered two-column grid", () => {
  render(
    <FactList look="boxed">
      <FactList.Item term="Open">localhost:3105/runs</FactList.Item>
      <FactList.Item term="Build" kind="code">
        4f2c1ab
      </FactList.Item>
    </FactList>,
  );
  const list = screen.getByText("Open").parentElement as HTMLElement;
  expect(list.localName).toBe("dl");
  expect([...list.children].map((child) => child.localName)).toEqual(["dt", "dd", "dt", "dd"]);
  const look = getComputedStyle(list);
  expect([look.display, look.gridTemplateColumns.split(" ")[0], look.borderTopColor]).toEqual(["grid", "88px", "rgb(30, 58, 82)"]);
  expect(getComputedStyle(screen.getByText("4f2c1ab")).fontFamily).toContain("Share Tech Mono");
  expect(getComputedStyle(screen.getByText("Open")).textTransform).toBe("uppercase");
});

test("FactList rows is the permission card's facts: one row per fact, no box", () => {
  render(
    <FactList look="rows">
      <FactList.Item term="Reason">
        <span>Install the browsers</span>
      </FactList.Item>
    </FactList>,
  );
  const term = screen.getByText("Reason");
  const row = term.parentElement as HTMLElement;
  expect(row.localName).toBe("div");
  expect(row.parentElement?.localName).toBe("dl");
  expect(getComputedStyle(row).display).toBe("flex");
  expect(getComputedStyle(term).width).toBe("88px");
  expect(getComputedStyle(row.parentElement as HTMLElement).borderTopWidth).toBe("0px");
});

test("FactList wrap is a profile card's facts: side by side, each term over its value, wrapping on a narrow line", async () => {
  render(
    <FactList look="wrap" data-part="profile-summary">
      <FactList.Item term="Worker skill">/fix-issue</FactList.Item>
      <FactList.Item term="Reviewers">CODEOWNERS</FactList.Item>
      <FactList.Item term="Dev server">npm run dev on port 4000</FactList.Item>
      <FactList.Item term="Merge method">squash</FactList.Item>
    </FactList>,
  );
  const term = screen.getByText("Worker skill");
  const fact = term.parentElement as HTMLElement;
  const list = fact.parentElement as HTMLElement;
  expect([list.localName, list.dataset["part"], fact.localName]).toEqual(["dl", "profile-summary", "div"]);
  expect([getComputedStyle(list).flexWrap, getComputedStyle(fact).flexDirection]).toEqual(["wrap", "column"]);
  expect(getComputedStyle(term).textTransform).toBe("uppercase");
  // The term sits over its value, and the next fact beside it while the line holds them.
  const value = screen.getByText("/fix-issue").getBoundingClientRect();
  expect(value.top).toBeGreaterThanOrEqual(term.getBoundingClientRect().bottom);
  expect(screen.getByText("Reviewers").getBoundingClientRect().top).toBe(term.getBoundingClientRect().top);
  await atWindow(PHONE_WINDOW, () => {
    for (const fact of list.children) {
      expect(fact.getBoundingClientRect().right).toBeLessThanOrEqual(list.getBoundingClientRect().right);
    }
  });
});

test("FactList panel is About's facts: a bordered panel, three a row in 1440's main, more on an ultra-wide one, one a row on the phone, a long path breaking anywhere (issue #60)", async () => {
  const path = "/home/reviewer-a/.local/share/dev.jarvis.hud/logs/a-very-long-folder-name-that-has-no-break-in-it/Jarvis.log";
  await atWindow(DESKTOP_WINDOW, () => {
    render(
      <div data-testid="main" style={{ width: 1100 }}>
        <FactList look="panel" data-part="about-facts">
          <FactList.Item term="Engine" kind="code">
            v0.4.0
          </FactList.Item>
          <FactList.Item term="Protocol" kind="code">
            4
          </FactList.Item>
          <FactList.Item term="GitHub">ok</FactList.Item>
          <FactList.Item term="Log" kind="code">
            {path}
          </FactList.Item>
        </FactList>
      </div>,
    );
    const term = screen.getByText("Engine");
    const fact = term.parentElement as HTMLElement;
    const list = fact.parentElement as HTMLElement;
    expect([list.localName, list.dataset["part"], fact.localName, getComputedStyle(fact).flexDirection]).toEqual(["dl", "about-facts", "div", "column"]);
    expect([getComputedStyle(list).display, getComputedStyle(list).borderTopColor]).toEqual(["grid", "rgb(30, 58, 82)"]);
    expect(getComputedStyle(term).textTransform).toBe("uppercase");
    // Three side by side, the fourth under the first.
    const tops = ["Engine", "Protocol", "GitHub", "Log"].map((word) => screen.getByText(word).getBoundingClientRect().top);
    expect(new Set(tops.slice(0, 3)).size).toBe(1);
    expect(tops[3]).toBeGreaterThan(tops[0]!);
    expect(getComputedStyle(list).gridTemplateColumns.split(" ")).toHaveLength(3);
    // An ultra-wide main (3440's, beside the rail): more facts a row, no panel of three stretched 3000px wide.
    screen.getByTestId("main").style.width = "3100px";
    expect(getComputedStyle(list).gridTemplateColumns.split(" ").length).toBeGreaterThanOrEqual(6);
  });
  await atWindow(PHONE_WINDOW, () => {
    screen.getByTestId("main").style.width = "";
    const list = screen.getByText("Engine").parentElement!.parentElement as HTMLElement;
    expect(getComputedStyle(list).gridTemplateColumns.split(" ")).toHaveLength(1);
    expect(screen.getByText(path).getBoundingClientRect().right).toBeLessThanOrEqual(list.getBoundingClientRect().right);
  });
});

/**
 * Where an element's first line of text sits: a zero-size inline block put before its text sits on
 * that line's baseline, so its bottom is the baseline. The term and the value differ in face and
 * size, so their tops never say whether they share a line.
 */
function firstBaseline(element: Element): number {
  const marker = document.createElement("span");
  marker.style.cssText = "display:inline-block;width:0;height:0";
  element.prepend(marker);
  const baseline = marker.getBoundingClientRect().bottom;
  marker.remove();
  return baseline;
}

/** How many lines an element's text takes. */
function linesOf(element: Element): number {
  const range = document.createRange();
  range.selectNodeContents(element);
  return new Set([...range.getClientRects()].map((rect) => Math.round(rect.bottom))).size;
}

const ONE_LINE = "Install the browsers";
const THREE_LINES = "Install the browsers the end-to-end tests need, then run";

test.each([
  ["rows", "300px"],
  ["boxed", "330px"],
] as const)("FactList %s: a term sits on the first line of its value, one line or three", (look, width) => {
  render(
    <div style={{ width }}>
      <FactList look={look}>
        <FactList.Item term="Reason">{ONE_LINE}</FactList.Item>
        <FactList.Item term="In" kind="code">
          {THREE_LINES}
        </FactList.Item>
      </FactList>
    </div>,
  );
  for (const [term, text, lines] of [
    ["Reason", ONE_LINE, 1],
    ["In", THREE_LINES, 3],
  ] as const) {
    const value = screen.getByText(text);
    expect(linesOf(value)).toBe(lines);
    expect(Math.abs(firstBaseline(screen.getByText(term)) - firstBaseline(value))).toBeLessThanOrEqual(1);
  }
});

test("FactList.Item refuses to render outside a FactList, as Card's parts do", () => {
  expect(() => render(<FactList.Item term="Reason">orphan</FactList.Item>)).toThrow("FactList.Item is used outside a FactList");
});

test("a path value breaks at its separators, not inside a folder's name", () => {
  render(
    <div style={{ width: "220px" }}>
      <FactList look="panel">
        <FactList.Item term="Log" kind="path">
          /home/reviewer-a/.local/share/dev.jarvis.hud/logs/Jarvis.log
        </FactList.Item>
      </FactList>
    </div>,
  );
  const value = screen.getByText((_, element) => element?.localName === "dd");
  expect(value.textContent).toBe("/home/reviewer-a/.local/share/dev.jarvis.hud/logs/Jarvis.log");
  expect(getComputedStyle(value).overflowWrap).toBe("break-word");
  expect(value.querySelectorAll("wbr").length).toBe(7);
});

test("FactList marked is the setup card's rows: the term, then the value with its mark at the end of its first line", async () => {
  // In a card's width (the Questions column holds a card about 420px wide inside).
  const rows = () =>
    render(
      <div style={{ width: 420 }}>
        <FactList look="marked">
          <FactList.Item term="Install" kind="code" mark={<span>FOUND</span>}>
            npm ci
          </FactList.Item>
          <FactList.Item term="PR template" kind="code" mark={<span>FOUND · A LONG FILE NAME OF ITS OWN</span>}>
            .github/a_long_folder_name/pull_request_template_of_this_repository.md
          </FactList.Item>
          <FactList.Item term="Board" tone="muted">
            none
          </FactList.Item>
          <FactList.Item term="Checks" tone="attention" mark={<span>NEEDS YOU</span>}>
            none found
          </FactList.Item>
        </FactList>
      </div>,
    );
  const box = (text: string) => screen.getByText(text).getBoundingClientRect();
  await atWindow(DESKTOP_WINDOW, () => {
    rows();
    const list = screen.getByText("Install").parentElement as HTMLElement;
    expect([...list.children].map((child) => child.localName)).toEqual(["dt", "dd", "dt", "dd", "dt", "dd", "dt", "dd"]);
    expect(getComputedStyle(list).gridTemplateColumns.split(" ")[0]).toBe("110px");
    // One line (one baseline, so tops may differ by the faces): the mark at the line's end, each box overlapping the other's height.
    expect([box("FOUND").top < box("npm ci").bottom, box("FOUND").bottom > box("npm ci").top, box("FOUND").left > box("npm ci").right]).toEqual([true, true, true]);
    // A value and a mark too wide for one line: the value wraps inside its own box, the mark stays at the right of its
    // first line (Ruling R47 of P4: each row one shape, never a mark on a line of its own).
    const value = screen.getByText(".github/a_long_folder_name/pull_request_template_of_this_repository.md");
    const mark = screen.getByText("FOUND · A LONG FILE NAME OF ITS OWN");
    expect(mark.getBoundingClientRect().top).toBeLessThan(value.getBoundingClientRect().top + 12);
    expect(mark.getBoundingClientRect().left).toBeGreaterThanOrEqual(value.getBoundingClientRect().right - 1);
    // The mark's slot ends at the cell's end (a mark longer than the room left wraps in it).
    expect(Math.round(mark.parentElement!.getBoundingClientRect().right)).toBe(Math.round((value.closest("dd") as HTMLElement).getBoundingClientRect().right));
    expect(box("Checks").top).toBeGreaterThan(box("Board").top);
    expect([getComputedStyle(screen.getByText("none")).color, getComputedStyle(screen.getByText("none found")).color]).toEqual(["rgb(143, 166, 186)", "rgb(242, 184, 75)"]);
    unmountAll();
  });
  await atWindow(PHONE_WINDOW, () => {
    rows();
    // On the phone the terms take 88px; a short value keeps its mark on its line.
    const list = screen.getByText("Install").parentElement as HTMLElement;
    expect(getComputedStyle(list).gridTemplateColumns.split(" ")[0]).toBe("88px");
    expect([box("FOUND").top < box("npm ci").bottom, box("FOUND").left > box("npm ci").right]).toEqual([true, true]);
    unmountAll();
  });
});

test("FactList.Item's mark needs the marked look", () => {
  expect(() =>
    render(
      <FactList look="rows">
        <FactList.Item term="Install" mark={<span>FOUND</span>}>
          npm ci
        </FactList.Item>
      </FactList>,
    ),
  ).toThrow("FactList.Item's mark needs the marked look, not rows");
});

test("a panel's fact with width row takes the whole row of the grid (P5-R30)", async () => {
  await atWindow(DESKTOP_WINDOW, () => {
    render(
      <FactList look="panel">
        <FactList.Item term="Engine">v0.7.0</FactList.Item>
        <FactList.Item term="Protocol">11</FactList.Item>
        <FactList.Item term="Data folder" kind="path" width="row">
          /home/reviewer-a/.local/share/jarvis-app
        </FactList.Item>
      </FactList>,
    );
    const cell = screen.getByText("Engine").parentElement!.getBoundingClientRect().width;
    const row = screen.getByText("Data folder").parentElement!.getBoundingClientRect().width;
    expect(row).toBeGreaterThan(2.5 * cell);
  });
});
