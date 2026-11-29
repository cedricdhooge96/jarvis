import { render, screen } from "@testing-library/react";
import { useState } from "react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { Card } from "./Card";
import { ListRow } from "./ListRow";

afterEach(unmountAll);

function Answered({ folding = false }: { folding?: boolean }) {
  const [expanded, setExpanded] = useState(false);
  return (
    <ListRow expanded={expanded} onToggle={() => setExpanded((open) => !open)} folding={folding} data-testid="row-q1">
      <ListRow.Head heading="Question · demo-101" relay="relayed 09:41" answer="Above the table, right-aligned" data-action="expand" />
      <ListRow.Detail>
        <p>The read-only card</p>
      </ListRow.Detail>
    </ListRow>
  );
}

test("ListRow toggles aria-expanded and shows its detail", async () => {
  render(<Answered />);
  const row = screen.getByTestId("row-q1");
  const toggle = screen.getByRole("button");

  // An article, its fold, the toggle with the heading, relay and answer.
  expect(row.localName).toBe("article");
  expect(toggle.parentElement?.parentElement).toBe(row);
  expect(toggle.getAttribute("type")).toBe("button");
  expect(toggle.dataset["action"]).toBe("expand");
  expect([...toggle.children].map((part) => part.textContent)).toEqual([
    "Question · demo-101",
    "relayed 09:41",
    "Above the table, right-aligned",
  ]);
  expect(toggle.getAttribute("aria-expanded")).toBe("false");
  expect(toggle.hasAttribute("aria-controls")).toBe(false);
  expect(screen.queryByText("The read-only card")).toBeNull();
  // The heading's mark says what a press does: "+ " opens, "- " folds.
  const heading = toggle.firstElementChild!;
  expect(getComputedStyle(heading, "::before").content).toBe('"+ "');

  await userEvent.click(toggle);

  expect(toggle.getAttribute("aria-expanded")).toBe("true");
  const detail = screen.getByText("The read-only card").parentElement!.parentElement!;
  expect(detail.parentElement).toBe(row);
  expect(toggle.getAttribute("aria-controls")).toBe(detail.id);
  expect(getComputedStyle(heading, "::before").content).toBe('"- "');
  // The detail unfolds as it opens (`.row-detail.unfold`).
  expect(getComputedStyle(detail).animationName).toBe("unfold");

  await userEvent.click(toggle);
  expect(toggle.getAttribute("aria-expanded")).toBe("false");
  expect(screen.queryByText("The read-only card")).toBeNull();
});

/*
 * A closed Question's row wears its card's own frame (the user, after 3c: "doesn't remain its styling and color"):
 * the card's border device in its tone, the heading and its mark in that tone, but on the panel's ground, never
 * the card's tint, so it cannot pass for an open card. A plain row (no Question's) is as it was.
 */
test("each toned row wears its card's frame on the panel's ground, its heading and mark in the tone; a plain row none", () => {
  const tones = {
    start: "--color-state-start",
    question: "--color-state-question",
    permission: "--color-state-permission",
    plan: "--color-state-plan",
    qa: "--color-state-qa",
    merge: "--color-state-merge",
  } as const;
  render(
    <>
      {(Object.keys(tones) as (keyof typeof tones)[]).map((tone) => (
        <div key={tone}>
          <ListRow expanded={false} onToggle={() => {}} folding={false} kind={tone} data-testid={`row-${tone}`}>
            <ListRow.Head heading={`Answered · ${tone}`} answer="Yes" />
          </ListRow>
          <Card kind={tone} entering={false} waits={false} data-testid={`card-${tone}`}>
            <Card.Title>{tone}</Card.Title>
          </Card>
        </div>
      ))}
      <ListRow expanded={false} onToggle={() => {}} folding={false} data-testid="plain">
        <ListRow.Head heading="Answered · demo-101" answer="Yes" />
      </ListRow>
    </>,
  );
  const probe = document.createElement("span");
  document.body.append(probe);
  const color = (token: string) => {
    probe.style.color = `var(${token})`;
    return getComputedStyle(probe).color;
  };
  const frame = (element: Element) => {
    const style = getComputedStyle(element);
    return ["Top", "Right", "Bottom", "Left"].map((edge) => `${style.getPropertyValue(`border-${edge.toLowerCase()}-width`)} ${style.getPropertyValue(`border-${edge.toLowerCase()}-color`)}`);
  };
  const headingOf = (row: HTMLElement) => row.querySelector("button")!.firstElementChild!;
  const plain = screen.getByTestId("plain");

  for (const [tone, token] of Object.entries(tones)) {
    const [row, card] = [screen.getByTestId(`row-${tone}`), screen.getByTestId(`card-${tone}`)];
    expect(frame(row), tone).toEqual(frame(card));
    expect(getComputedStyle(row).borderTopStyle, tone).toBe(getComputedStyle(card).borderTopStyle);
    // A closed row never glows.
    expect(getComputedStyle(row).animationName, tone).toBe("none");
    expect(getComputedStyle(row).borderTopColor, tone).toBe(color(token));
    // Still a closed row: the panel's ground, never the open card's tint.
    expect(getComputedStyle(row).backgroundColor, tone).toBe(getComputedStyle(plain).backgroundColor);
    expect(getComputedStyle(row).backgroundColor, tone).not.toBe(getComputedStyle(card).backgroundColor);
    expect(getComputedStyle(headingOf(row)).color, tone).toBe(color(token));
    expect(getComputedStyle(headingOf(row), "::before").color, tone).toBe(color(token));
  }
  // The permission row is dashed all round, as its card is (board 5.10: no left rule).
  expect(getComputedStyle(screen.getByTestId("row-permission")).borderLeftWidth).toBe("1px");
  expect(getComputedStyle(screen.getByTestId("row-permission")).borderTopStyle).toBe("dashed");
  // Each kind its own colour: the plan row violet, the merge row green, not the question's gold.
  expect(getComputedStyle(screen.getByTestId("row-plan")).borderTopColor).toBe("rgb(195, 155, 255)");
  expect(getComputedStyle(screen.getByTestId("row-merge")).borderTopColor).toBe("rgb(91, 227, 154)");

  expect(getComputedStyle(plain).borderTopColor).toBe(color("--color-edge"));
  expect(getComputedStyle(plain).borderLeftColor).toBe(color("--color-edge"));
  expect(getComputedStyle(plain).borderLeftWidth).toBe("1px");
  expect(getComputedStyle(headingOf(plain)).color).toBe(color("--color-fg-muted"));
  expect(getComputedStyle(headingOf(plain), "::before").color).toBe(color("--color-accent"));
  probe.remove();
});

test("ListRow folds in when it is folding, and leaves out the relay it has none of", () => {
  render(
    <>
      <ListRow expanded={false} onToggle={() => {}} folding data-testid="folding">
        <ListRow.Head heading="Question" answer="Yes" />
      </ListRow>
      <ListRow expanded={false} onToggle={() => {}} folding={false} data-testid="still">
        <ListRow.Head heading="Question" answer="No" />
      </ListRow>
    </>,
  );
  expect(getComputedStyle(screen.getByTestId("folding")).animationName).toBe("fold-in");
  expect(getComputedStyle(screen.getByTestId("still")).animationName).toBe("none");
  expect(screen.getByTestId("still").querySelector("button")?.children).toHaveLength(2);
});

test("ListRow unfolds only right after the click, not when a row kept open mounts again", async () => {
  // The unfold is the click's alone; the
  // expanded state outlives the row (another Item selected, then this one again).
  function Kept() {
    const [shown, setShown] = useState(true);
    const [expanded, setExpanded] = useState(false);
    return (
      <>
        <button type="button" onClick={() => setShown((now) => !now)}>
          Away and back
        </button>
        {shown ? (
          <ListRow expanded={expanded} onToggle={() => setExpanded((open) => !open)} folding={false} data-testid="row-q1">
            <ListRow.Head heading="Question · demo-101" answer="Above the table" data-action="expand" />
            <ListRow.Detail>
              <p>The read-only card</p>
            </ListRow.Detail>
          </ListRow>
        ) : null}
      </>
    );
  }
  render(<Kept />);
  const detail = () => screen.getByText("The read-only card").parentElement!.parentElement!;

  await userEvent.click(screen.getByRole("button", { name: /Question/ }));
  expect(getComputedStyle(detail()).animationName).toBe("unfold");

  await userEvent.click(screen.getByRole("button", { name: "Away and back" }));
  await userEvent.click(screen.getByRole("button", { name: "Away and back" }));

  expect(screen.getByRole("button", { name: /Question/ }).getAttribute("aria-expanded")).toBe("true");
  expect(getComputedStyle(detail()).animationName).toBe("none");
});

/** The box of an element's text, not of the element: the line its glyphs take. */
function textBox(element: Element): DOMRect {
  const range = document.createRange();
  range.selectNodeContents(element);
  return range.getBoundingClientRect();
}

test("a one-line head sits in the middle of its 44px row, its heading and relay on one baseline", async () => {
  // A dismissed Question's row: its heading and relay, no answer.
  render(
    <ListRow expanded={false} onToggle={() => {}} folding={false}>
      <ListRow.Head heading="Dismissed · demo-101" relay="relayed 09:41" answer="" />
    </ListRow>,
  );
  for (const size of [DESKTOP_WINDOW, PHONE_WINDOW]) {
    await atWindow(size, () => {
      const toggle = screen.getByRole("button").getBoundingClientRect();
      const heading = textBox(screen.getByText("Dismissed · demo-101"));
      const relay = textBox(screen.getByText("relayed 09:41"));
      expect(toggle.height).toBe(44);
      expect(Math.abs(heading.top - toggle.top - (toggle.bottom - heading.bottom))).toBeLessThanOrEqual(1);
      expect(Math.abs(heading.bottom - relay.bottom)).toBeLessThanOrEqual(1);
    });
  }
});

test("a relay too long to sit beside its heading takes its own line under it, so the heading keeps its line", async () => {
  // A refused answer's relay on a later round's QA row: the longest head a row has (minor 5 of the 3c review).
  render(
    <ListRow expanded={false} onToggle={() => {}} folding={false} kind="qa">
      <ListRow.Head heading="Answered · QA · demo-105 · round 2 · 09:59" relay="Not taken 09:41: answer one of the options" answer="QA1 PASS" />
    </ListRow>,
  );
  await atWindow(PHONE_WINDOW, () => {
    const heading = textBox(screen.getByText("Answered · QA · demo-105 · round 2 · 09:59"));
    const relay = screen.getByText("Not taken 09:41: answer one of the options");
    const lineHeight = Number.parseFloat(getComputedStyle(relay).lineHeight);
    // The heading on one line, the relay under it from the heading's left edge (its "+ " mark's).
    expect(heading.height).toBeLessThan(lineHeight * 1.5);
    expect(textBox(relay).top).toBeGreaterThanOrEqual(heading.bottom - 1);
    const headingLeft = screen.getByText("Answered · QA · demo-105 · round 2 · 09:59").getBoundingClientRect().left;
    expect(Math.abs(textBox(relay).left - headingLeft)).toBeLessThanOrEqual(1);
  });
});

test("an answer too long for its line is cut on a desktop (whole in its tooltip), whole on the phone, which has no hover", async () => {
  const long = `Put the export button above the table, right-aligned, beside the filter, ${"and keep it there ".repeat(4)}`.trim();
  render(
    <div style={{ width: "320px" }}>
      <ListRow expanded={false} onToggle={() => {}} folding={false}>
        <ListRow.Head heading="Question · demo-101" answer={long} />
      </ListRow>
    </div>,
  );
  const answer = screen.getByText(long);
  // In lines of its own font: a 1.25 leading at most.
  const lines = () => answer.getBoundingClientRect().height / (1.25 * Number.parseFloat(getComputedStyle(answer).fontSize));
  await atWindow(DESKTOP_WINDOW, () => {
    expect(lines()).toBeLessThan(1.5);
    expect(answer.scrollWidth).toBeGreaterThan(answer.clientWidth);
  });
  await atWindow(PHONE_WINDOW, () => {
    expect(lines()).toBeGreaterThan(1.5);
    expect(answer.scrollWidth).toBeLessThanOrEqual(answer.clientWidth);
  });
});
