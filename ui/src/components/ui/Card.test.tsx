import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, test } from "vitest";
import type { AskKind } from "../../model/ask";
import "../../index.css";
import { atWindow, PHONE_WINDOW, unmountAll } from "../test-support";
import { Button } from "./Button";
import { Card } from "./Card";

afterEach(unmountAll);

function Question({ entering, waits = true }: { entering: boolean; waits?: boolean }) {
  return (
    <Card kind="question" entering={entering} waits={waits} data-testid="question-q-1">
      <Card.Head label="Question · demo-101" time="asked 09:30" />
      <Card.Title>Where does the Export button go?</Card.Title>
      <Card.Draft>{"First line\nsecond line"}</Card.Draft>
      <Card.Evidence>The run list already puts its table actions above it.</Card.Evidence>
    </Card>
  );
}

test("Card plays card-enter only while entering", () => {
  const { rerender } = render(<Question entering />);
  const card = screen.getByTestId("question-q-1");
  expect(getComputedStyle(card).animationName).toBe("card-enter");

  rerender(<Question entering={false} waits={false} />);
  expect(getComputedStyle(card).animationName).toBe("none");
});

test("Card is an article named by its title, with the question head and the draft kept as written", () => {
  render(<Question entering={false} />);
  const card = screen.getByRole("article", { name: "Where does the Export button go?" });
  const look = getComputedStyle(card);
  // `.card`: a gold border on the gold tint, 14px in under 1200px (the test browser's width).
  expect([look.borderTopColor, look.backgroundColor, look.paddingTop]).toEqual(["rgb(242, 184, 75)", "rgb(23, 19, 10)", "14px"]);
  const [label, time] = [...(card.firstElementChild?.children ?? [])] as HTMLElement[];
  expect(label?.textContent).toBe("Question · demo-101");
  expect(getComputedStyle(label as HTMLElement).color).toBe("rgb(242, 184, 75)");
  expect(time?.textContent).toBe("asked 09:30");
  expect(getComputedStyle(time as HTMLElement).color).toBe("rgb(242, 184, 75)");
  const draft = screen.getByText(/First line/);
  expect(getComputedStyle(draft).whiteSpace).toBe("pre-wrap");
  expect(getComputedStyle(draft).borderTopColor).toBe("rgb(30, 58, 82)");
});

const GOLD = "rgb(242, 184, 75)";
const GOLD_TINT = "rgb(23, 19, 10)";

/** One card of each kind: its frame (`flow.css` `.card.k-*`), the colour of its head, and its glow's time. */
const KINDS: { kind: AskKind; name: string; border: string; style: string; ground: string; glow: string }[] = [
  { kind: "start", name: "a start card is gold on its tint", border: GOLD, style: "solid", ground: GOLD_TINT, glow: "2.4s" },
  { kind: "question", name: "a question card is gold on its tint", border: GOLD, style: "solid", ground: GOLD_TINT, glow: "2.4s" },
  { kind: "review", name: "a Review card is gold on its tint (board R.5)", border: GOLD, style: "solid", ground: GOLD_TINT, glow: "2.4s" },
  { kind: "permission", name: "a permission card is dashed gold on its tint", border: GOLD, style: "dashed", ground: GOLD_TINT, glow: "1.2s" },
  { kind: "plan", name: "a plan card is violet on its tint", border: "rgb(195, 155, 255)", style: "solid", ground: "rgb(26, 19, 48)", glow: "2.4s" },
  { kind: "qa", name: "a QA card is orange on its tint", border: "rgb(255, 140, 66)", style: "solid", ground: "rgb(31, 16, 8)", glow: "2.4s" },
  { kind: "merge", name: "a merge card is green on its tint", border: "rgb(91, 227, 154)", style: "solid", ground: "rgb(12, 31, 22)", glow: "2.4s" },
];

describe("each kind wears its colour (board 0.2 c)", () => {
  for (const { kind, name, border, style, ground, glow } of KINDS) {
    test(`${name}, 1px all round, its head in the colour, its glow ${glow}`, () => {
      render(
        <Card kind={kind} entering={false} waits>
          <Card.Head label={`${kind} · demo-101`} time="asked 09:30" />
          <Card.Title>The card of {kind}</Card.Title>
        </Card>,
      );
      const card = screen.getByRole("article", { name: `The card of ${kind}` });
      const look = getComputedStyle(card);
      expect([look.borderTopColor, look.borderTopStyle, look.borderTopWidth, look.borderLeftWidth, look.borderLeftStyle, look.backgroundColor]).toEqual([
        border,
        style,
        "1px",
        "1px",
        style,
        ground,
      ]);
      expect([look.animationName, look.animationDuration, look.animationIterationCount]).toEqual(["card-glow", glow, "infinite"]);
      expect(look.getPropertyValue("--card-glow").trim()).not.toBe("");
      const [label, time] = [...(card.firstElementChild?.children ?? [])] as HTMLElement[];
      expect([getComputedStyle(label!).color, getComputedStyle(time!).color], "the head's two parts wear the kind's colour").toEqual([border, border]);
    });
  }
});

test("a card that waits glows, a closed one does not, and a new card enters before it glows", () => {
  const { rerender } = render(<Question entering={false} waits />);
  const card = screen.getByTestId("question-q-1");
  expect(getComputedStyle(card).animationName).toBe("card-glow");

  rerender(<Question entering waits />);
  expect(getComputedStyle(card).animationName).toBe("card-enter");

  rerender(<Question entering={false} waits={false} />);
  expect(getComputedStyle(card).animationName).toBe("none");
});

test("a permission head has no lock, and the card no left rule; its command is a focusable box", () => {
  render(
    <Card kind="permission" entering={false} waits={false}>
      <Card.Head label="Permission · demo-101 · gh-101" time="asked 09:31" />
      <Card.Title>gh-101 asks to run a command</Card.Title>
      <Card.Command aria-label="Command">{"rm -rf <b>"}</Card.Command>
      <Card.Decision>You denied it 09:40</Card.Decision>
    </Card>,
  );
  const card = screen.getByRole("article", { name: "gh-101 asks to run a command" });
  expect(getComputedStyle(card).borderLeftWidth).toBe("1px");
  expect(card.firstElementChild?.querySelector("svg")).toBeNull();
  const label = screen.getByText("Permission · demo-101 · gh-101");
  expect(getComputedStyle(label).color).toBe(GOLD);
  const command = screen.getByLabelText("Command");
  expect(command.tagName).toBe("PRE");
  expect(command.tabIndex).toBe(0);
  expect(command.textContent).toBe("rm -rf <b>");
  // `.perm-decision`: a closed prompt's decision, a gold mono line.
  const decision = screen.getByText("You denied it 09:40");
  expect([decision.localName, getComputedStyle(decision).color, getComputedStyle(decision).fontSize]).toEqual(["p", GOLD, "14px"]);
  expect(getComputedStyle(decision).fontFamily).toContain("Share Tech Mono");
});

test("Card.Status says where the Question stands, in the attention tone, named by its data-status", () => {
  render(
    <Card kind="question" entering={false} waits={false}>
      <Card.Head label="Question · demo-101" time="asked 09:30" />
      <Card.Status status="waiting">waiting for you</Card.Status>
      <Card.Title>Where does the Export button go?</Card.Title>
    </Card>,
  );
  const status = screen.getByText("waiting for you");
  expect(status.dataset["status"]).toBe("waiting");
  expect(getComputedStyle(status).color).toBe("rgb(242, 184, 75)");
  expect(getComputedStyle(status).fontFamily).toContain("Share Tech Mono");
});

test("Card.Note breaks a long unbroken word anywhere, so a quoted answer never runs past the card", () => {
  render(
    <div style={{ width: "200px" }}>
      <Card kind="question" entering={false} waits={false}>
        <Card.Title>Who reviews acme/demo?</Card.Title>
        <Card.Note>{`Your answer "${"x".repeat(120)}" was not taken: not a GitHub login`}</Card.Note>
      </Card>
    </div>,
  );
  const note = screen.getByText(/was not taken/);
  expect(getComputedStyle(note).overflowWrap).toBe("anywhere");
  expect(note.scrollWidth).toBeLessThanOrEqual(note.clientWidth);
});

test("Card's parts refuse to render outside a Card", () => {
  expect(() => render(<Card.Title>Orphan</Card.Title>)).toThrow("Card.Title is used outside a Card");
});

test("the MERGE? card's parts: the size line in muted mono, the links' row, and a note in the attention tone", () => {
  render(
    <Card kind="merge" entering={false} waits data-testid="question-merge">
      <Card.Head label="MERGE? · #31 · PR #58" time="acme/api" />
      <Card.Title>Cache the token</Card.Title>
      <Card.Size>3 files · +64 −9 · squash</Card.Size>
      <Card.Links>
        <a href="https://example.test/pr">Open the PR</a>
        <a href="https://example.test/pr/files">See the diff</a>
      </Card.Links>
      <Card.Note tone="attention">You are the only check.</Card.Note>
      <Card.Note>You answered: Wait</Card.Note>
    </Card>,
  );
  const size = getComputedStyle(screen.getByText("3 files · +64 −9 · squash"));
  expect([size.color, size.fontSize, size.fontFamily.includes("Share Tech Mono")]).toEqual(["rgb(143, 166, 186)", "12px", true]);
  const links = screen.getByText("Open the PR").parentElement!;
  expect([getComputedStyle(links).display, getComputedStyle(links).columnGap]).toEqual(["flex", "16px"]);
  expect(getComputedStyle(screen.getByText("You are the only check.")).color).toBe("rgb(242, 184, 75)");
  expect(getComputedStyle(screen.getByText("You answered: Wait")).color).toBe("rgb(220, 234, 245)");
  // The head's right side is the repository (R17), in the merge green.
  expect(getComputedStyle(screen.getByText("acme/api")).color).toBe("rgb(91, 227, 154)");
});

test("Card.Draft in the mono face: the clean-up card's file box, its lines kept", () => {
  render(
    <Card kind="question" entering={false} waits>
      <Card.Title>Keep or remove?</Card.Title>
      <Card.Draft face="mono" id="files">
        {"orders/List.tsx · 14 lines\nscratch/notes.md · new file"}
      </Card.Draft>
      <Card.Draft>Plain words</Card.Draft>
    </Card>,
  );
  const mono = screen.getByText(/orders\/List\.tsx/);
  const plain = getComputedStyle(screen.getByText("Plain words"));

  expect([mono.id, mono.innerText]).toEqual(["files", "orders/List.tsx · 14 lines\nscratch/notes.md · new file"]);
  expect([getComputedStyle(mono).fontFamily.includes("Share Tech Mono"), getComputedStyle(mono).fontSize]).toEqual([true, "12px"]);
  expect(plain.fontFamily.includes("Share Tech Mono")).toBe(false);
  expect(getComputedStyle(mono).borderTopColor).toBe(plain.borderTopColor);
});

const VIOLET = "rgb(195, 155, 255)";

describe("the Plan card's parts (boards 5.2, 5.3 and 5.9)", () => {
  function Plan({ expanded = false }: { expanded?: boolean }) {
    return (
      <Card kind="plan" entering={false} waits>
        <Card.Head label="PLAN · #102 · acme/demo" time="5 files · risk low" />
        <Card.Title>Add CSV export</Card.Title>
        <Card.Field label="Outcome">The user downloads a file.</Card.Field>
        <Card.Field label="Changes">
          <Card.List>
            <li>An export endpoint.</li>
            <li>A CSV formatter.</li>
          </Card.List>
        </Card.Field>
        <Card.Strip look="doubt" label="The reviewer doubts">
          The plan never says which columns the CSV keeps.
        </Card.Strip>
        <Card.Strip look="missing" label="No review">
          the reviewer failed twice
        </Card.Strip>
        <Card.Foot>
          <span>Reviewer: doubts, 1 point · 96 words</span>
          <Card.Fold expanded={expanded} controls="detail" onToggle={() => {}}>
            {expanded ? "− Detail" : "+ Detail"}
          </Card.Fold>
        </Card.Foot>
        <Card.Section id="detail" label="Code map">
          <Card.Pairs lines={[["orders/routes.ts", "The orders API."], ["lib/csv.ts", "New."]]} />
        </Card.Section>
      </Card>
    );
  }

  test("a field's label is in the card's kind's ink; its lines are a list with bullets", () => {
    render(<Plan />);

    expect(getComputedStyle(screen.getByText("Outcome")).color).toBe(VIOLET);
    expect(getComputedStyle(screen.getByText("Outcome")).textTransform).toBe("uppercase");
    const list = screen.getByRole("list");
    expect(screen.getAllByRole("listitem").map((each) => each.textContent)).toEqual(["An export endpoint.", "A CSV formatter."]);
    expect([getComputedStyle(list).listStyleType, getComputedStyle(list).paddingLeft]).toEqual(["disc", "18px"]);
  });

  test("no_review_has_a_dashed_edge: a strip is gold with its words in pale gold, the doubt's solid on the gold tint, the no-review's dashed on the dark fill (D1)", () => {
    render(<Plan />);

    const doubt = screen.getByText("The reviewer doubts").parentElement!;
    expect([getComputedStyle(doubt).borderTopColor, getComputedStyle(doubt).borderTopStyle, getComputedStyle(doubt).backgroundColor]).toEqual(["rgb(242, 184, 75)", "solid", "rgb(23, 19, 10)"]);
    expect(getComputedStyle(screen.getByText("The reviewer doubts")).color).toBe("rgb(242, 184, 75)");
    expect(getComputedStyle(screen.getByText("The plan never says which columns the CSV keeps.")).color).toBe("rgb(247, 220, 164)");
    // Dashed means something is missing (as MACHINE DOWN); it stays gold, the user acts.
    const none = screen.getByText("No review").parentElement!;
    expect([getComputedStyle(none).borderTopColor, getComputedStyle(none).borderTopStyle, getComputedStyle(none).backgroundColor]).toEqual(["rgb(242, 184, 75)", "dashed", "rgb(5, 9, 15)"]);
    expect(getComputedStyle(screen.getByText("the reviewer failed twice")).color).toBe("rgb(247, 220, 164)");
  });

  test("the foot has a violet rule above it; its fold is a button named by its words that says whether it is open", () => {
    const { rerender } = render(<Plan />);

    const foot = screen.getByText("Reviewer: doubts, 1 point · 96 words").parentElement!;
    expect([getComputedStyle(foot).borderTopColor, getComputedStyle(foot).borderTopWidth]).toEqual(["rgb(58, 47, 92)", "1px"]);
    const fold = screen.getByRole("button", { name: "+ Detail" });
    expect([fold.getAttribute("aria-expanded"), fold.getAttribute("aria-controls"), getComputedStyle(fold).color]).toEqual(["false", "detail", VIOLET]);
    rerender(<Plan expanded />);
    expect(screen.getByRole("button", { name: "− Detail" }).getAttribute("aria-expanded")).toBe("true");
  });

  test("a section is a labelled block under a rule; its pairs are a term in mono and its words", () => {
    render(<Plan />);

    const section = screen.getByRole("region", { name: "Code map" });
    expect([section.id, getComputedStyle(section).borderTopColor]).toEqual(["detail", "rgb(58, 47, 92)"]);
    const terms = [...section.querySelectorAll("dt")];
    expect(terms.map((term) => term.textContent)).toEqual(["orders/routes.ts", "lib/csv.ts"]);
    expect(getComputedStyle(terms[0]!).fontFamily).toContain("Share Tech Mono");
    expect([...section.querySelectorAll("dd")].map((each) => each.textContent)).toEqual(["The orders API.", "New."]);
  });
});

test("Card.Title takes an aside at its line's end, on the same row as the heading", () => {
  render(
    <Card kind="plan" entering={false} waits={false}>
      <Card.Title aside={<button type="button">− Detail</button>}>Add CSV export</Card.Title>
    </Card>,
  );

  const heading = screen.getByRole("heading", { name: "Add CSV export" });
  const aside = screen.getByRole("button", { name: "− Detail" });
  expect(aside.parentElement).toBe(heading.parentElement);
  expect(getComputedStyle(heading.parentElement!).display).toBe("flex");
  expect(aside.getBoundingClientRect().right).toBeGreaterThan(heading.getBoundingClientRect().right);
});

test("Card.Fold keeps its words on one line and takes the room they need, whatever the title does (parity judge M3)", () => {
  render(
    <Card kind="plan" entering={false} waits={false}>
      <Card.Title
        aside={
          <Card.Fold expanded controls="detail" onToggle={() => {}}>
            − Detail
          </Card.Fold>
        }
      >
        Add CSV export to the orders list, with the filter the user set
      </Card.Title>
    </Card>,
  );

  const style = getComputedStyle(screen.getByRole("button", { name: "− Detail" }));
  expect([style.whiteSpace, style.flexShrink]).toEqual(["nowrap", "0"]);
});

test("Card.Box is a named group in the attention edge, inside the card's own frame", () => {
  render(
    <Card kind="permission" entering={false} waits data-testid="question-p-1">
      <Card.Title>gh-15 asks to run a command</Card.Title>
      <Card.Box aria-label="Always allow in this repository">
        <Card.Evidence>Cut words from the end.</Card.Evidence>
      </Card.Box>
    </Card>,
  );
  const box = screen.getByRole("group", { name: "Always allow in this repository" });
  expect([getComputedStyle(box).borderTopStyle, getComputedStyle(box).borderTopColor]).toEqual(["solid", "rgb(242, 184, 75)"]);
  expect(getComputedStyle(screen.getByTestId("question-p-1")).borderTopStyle).toBe("dashed");
});

test("Card.DraftList boxes drafted lines as the draft does, one bullet each (board 4.2's Done when)", () => {
  render(
    <Card kind="question" entering={false} waits>
      <Card.Title>Add CSV export to the orders list</Card.Title>
      <Card.Draft>The orders list has no export.</Card.Draft>
      <Card.DraftList lines={["The file has the rows that the filter shows.", "A list with 0 rows gives a file with headers only."]} />
    </Card>,
  );
  const list = screen.getByRole("list");
  expect([...list.querySelectorAll("li")].map((line) => line.textContent)).toEqual(["The file has the rows that the filter shows.", "A list with 0 rows gives a file with headers only."]);
  const draft = getComputedStyle(screen.getByText("The orders list has no export."));
  const box = getComputedStyle(list);
  expect([box.borderTopColor, box.backgroundColor]).toEqual([draft.borderTopColor, draft.backgroundColor]);
  expect(box.listStyleType).toBe("disc");
});

test("on a phone Card.Actions keeps each label on one line: the row wraps before a label does (parity M3)", async () => {
  render(
    <div style={{ width: 330 }}>
      <Card kind="start" entering={false} waits>
        <Card.Actions>
          <Button variant="primary">Start 4</Button>
          <Button variant="attention-secondary">Start selected</Button>
          <Button variant="dim">Not now</Button>
        </Card.Actions>
      </Card>
    </div>,
  );
  await atWindow(PHONE_WINDOW, () => {
    for (const button of screen.getAllByRole("button")) {
      const range = document.createRange();
      range.selectNodeContents(button);
      expect(range.getClientRects().length, `${button.textContent} on one line`).toBe(1);
    }
  });
});

test("a failed step's reason sits under the title in red mono (board 5.14's FAILS)", () => {
  render(
    <Card kind="question" entering={false} waits data-testid="question-fail-1">
      <Card.Head label="QUESTION · #15" time="asked 12:00" />
      <Card.Title>Checks failed</Card.Title>
      <Card.Reason>checks still fail: npm test</Card.Reason>
    </Card>,
  );
  const reason = screen.getByText("checks still fail: npm test");
  expect(getComputedStyle(reason).color).toBe("rgb(255, 90, 102)");
  expect(getComputedStyle(reason).fontFamily).toMatch(/Share Tech Mono/);
});

test("Card.MonoLines shows each line of evidence in mono, a line each, unboxed (board 5.6)", () => {
  render(
    <Card kind="report" entering={false} waits data-testid="question-report-1">
      <Card.Head label="REPORT · #15 · flow Research" time="acme/demo" />
      <Card.Title>Why are exports slow?</Card.Title>
      <Card.Field label="Evidence">
        <Card.MonoLines data-part="evidence" lines={["orders/query.ts:88 · no index on created_at", "orders/export.ts:21"]} />
      </Card.Field>
    </Card>,
  );
  const lines = screen.getByTestId("question-report-1").querySelector<HTMLElement>("[data-part=evidence]")!;
  expect([...lines.children].map((line) => line.textContent)).toEqual(["orders/query.ts:88 · no index on created_at", "orders/export.ts:21"]);
  expect(getComputedStyle(lines).fontFamily).toMatch(/Share Tech Mono/);
  expect(getComputedStyle(lines).borderTopWidth).toBe("0px");
  // The REPORT card's frame and head are cyan (board 5.6).
  expect(getComputedStyle(screen.getByTestId("question-report-1")).borderTopColor).toBe("rgb(79, 216, 255)");
});

test("Card.Ruled sets what follows under the kind's rule, with no label (board 5.7)", () => {
  render(
    <Card kind="design" entering={false} waits data-testid="question-design-1">
      <Card.Head label="DESIGN · #21 · flow Brainstorm" time="about 110 words" />
      <Card.Title>Faster exports</Card.Title>
      <Card.Ruled>
        <span>Make issues from this</span>
      </Card.Ruled>
    </Card>,
  );
  const ruled = screen.getByText("Make issues from this").parentElement!;
  // The design card's violet edge (`k-pl`'s rule, #3a2f5c), as the plan card's.
  expect(getComputedStyle(ruled).borderTopColor).toBe("rgb(58, 47, 92)");
  expect(getComputedStyle(ruled).borderTopWidth).toBe("1px");
});

// Board R.7: the rows a Confirm approves are 12px mono, so each stays on one line at 1440.
test("Card.MonoLines small is 12px", () => {
  render(
    <Card kind="review" entering={false} waits data-testid="question-b7-approve-1">
      <Card.Head label="Approve 2? · Reviews" time="fast lane" />
      <Card.Title>Approve these 2 PRs?</Card.Title>
      <Card.MonoLines data-part="lane-rows" size="small" lines={["acme/web-app #415 Bump vite from 7.1 to 7.2"]} />
    </Card>,
  );
  const lines = screen.getByTestId("question-b7-approve-1").querySelector<HTMLElement>("[data-part=lane-rows]")!;
  expect(getComputedStyle(lines).fontSize).toBe("12px");
});

// Board R.7: the rows a Confirm approves, ruled above and under in the gold card's edge (#3a2f14).
test("Card.Ruled around rules its part above and under", () => {
  render(
    <Card kind="review" entering={false} waits data-testid="question-b7-approve-1">
      <Card.Head label="Approve 2? · Reviews" time="fast lane" />
      <Card.Title>Approve these 2 PRs?</Card.Title>
      <Card.Ruled look="around">
        <span>acme/web-app #415 Bump vite</span>
      </Card.Ruled>
    </Card>,
  );
  const ruled = getComputedStyle(screen.getByText("acme/web-app #415 Bump vite").parentElement!);
  expect(ruled.borderTopColor).toBe("rgb(58, 47, 20)");
  expect(ruled.borderBottomColor).toBe("rgb(58, 47, 20)");
  expect(ruled.borderBottomWidth).toBe("1px");
});

// The Review desk Task 12 (board R.5): the Review card's answers two abreast, stacked on the phone's More answers, and the
// two skips at the row's ends.
test("Card.Answers puts its answers two abreast, or one under the other; Card.Spread puts two controls at the row's ends", () => {
  render(
    <Card kind="review" entering={false} waits={false}>
      <Card.Title>Bump spring-boot from 3.4 to 3.5</Card.Title>
      <Card.Answers>
        <Button>Approve</Button>
        <Button>Comment</Button>
      </Card.Answers>
      <Card.Answers look="stack">
        <Button>Take over</Button>
        <Button>Request changes</Button>
      </Card.Answers>
      <Card.Spread>
        <Button>Skip for now</Button>
        <Button>Skip</Button>
      </Card.Spread>
    </Card>,
  );
  const box = (name: string) => screen.getByRole("button", { name }).getBoundingClientRect();
  expect(box("Approve").top).toBe(box("Comment").top);
  expect(box("Approve").width).toBe(box("Comment").width);
  expect(box("Request changes").top).toBeGreaterThan(box("Take over").bottom - 1);
  const card = screen.getByRole("article").getBoundingClientRect();
  expect(card.right - box("Skip").right).toBeLessThan(card.right - box("Skip for now").right);
  expect(box("Skip").right).toBeGreaterThan(card.right - 30);
});

// The Review desk Task 12 fix round 1 (board R.5): the skip line at the card's end, and risk and proposal apart.
test("Card.Evidence aligns to the end, and Card.Size spaced puts its parts apart with no separator", () => {
  render(
    <Card kind="review" entering={false} waits={false}>
      <Card.Title>Add a timeout</Card.Title>
      <Card.Size look="spaced">
        <span>Risk low</span>
        <span>Proposed: approve</span>
      </Card.Size>
      <Card.Evidence align="end">Skip ends the item.</Card.Evidence>
      <Card.Evidence>Why Jarvis asks.</Card.Evidence>
    </Card>,
  );
  expect(getComputedStyle(screen.getByText("Skip ends the item.")).textAlign).toBe("right");
  expect(getComputedStyle(screen.getByText("Why Jarvis asks.")).textAlign).not.toBe("right");
  const [risk, proposal] = [screen.getByText("Risk low").getBoundingClientRect(), screen.getByText("Proposed: approve").getBoundingClientRect()];
  expect(proposal.top).toBe(risk.top);
  expect(proposal.left - risk.right).toBe(10);
});

// The Review desk Task 19b (board R.6): a deep review's thread, its place in cyan mono, its mark and controls on one row,
// its words under them, in the draft box.
test("Card.Thread draws a draft thread in the draft box", () => {
  render(
    <Card kind="review" entering={false} waits={false}>
      <Card.Title>Add a timeout to the example runner</Card.Title>
      <Card.Thread place="runner/exec.rs:88" mark={<span>Blocks</span>} actions={<Button variant="dim">Drop</Button>}>
        On timeout the child keeps running.
      </Card.Thread>
    </Card>,
  );
  const place = screen.getByText("runner/exec.rs:88");
  expect(getComputedStyle(place).color).toBe("rgb(79, 216, 255)");
  expect(getComputedStyle(place).fontFamily).toMatch(/Mono/);
  const box = screen.getByText("On timeout the child keeps running.").closest("[data-part=draft-thread]")!;
  expect(getComputedStyle(box).borderTopColor).toBe("rgb(30, 58, 82)");
  expect(box.contains(screen.getByRole("button", { name: "Drop" }))).toBe(true);
});

// The Review desk Task 19b fix round 1 (board R.6, `.opt` at 1fr 1fr 1fr): a draft's three answers in one row.
test("Card.Answers row puts three answers abreast", () => {
  render(
    <Card kind="review" entering={false} waits={false}>
      <Card.Title>Add a timeout to the example runner</Card.Title>
      <Card.Answers look="row">
        <Button>Request changes</Button>
        <Button>Comment</Button>
        <Button>Approve</Button>
      </Card.Answers>
    </Card>,
  );
  const box = (name: string) => screen.getByRole("button", { name }).getBoundingClientRect();
  expect([box("Comment").top, box("Approve").top]).toEqual([box("Request changes").top, box("Request changes").top]);
});

// The Review desk Task 19b fix round 2 (board R.6's fork card): the draft box holds a line and a field under it.
test("Card.DraftBox frames a line and a field in the draft box", () => {
  render(
    <Card kind="review" entering={false} waits={false}>
      <Card.Title>Fix the help text of the import command</Card.Title>
      <Card.DraftBox>
        <span>Head in a fork: only the reviewers read the code.</span>
        <textarea aria-label="Summary" defaultValue="1 finding." />
      </Card.DraftBox>
    </Card>,
  );
  const box = screen.getByRole("textbox", { name: "Summary" }).parentElement!;
  expect(box.contains(screen.getByText("Head in a fork: only the reviewers read the code."))).toBe(true);
  expect(getComputedStyle(box).borderTopColor).toBe("rgb(30, 58, 82)");
  expect(screen.getByText("Head in a fork: only the reviewers read the code.").getBoundingClientRect().bottom).toBeLessThanOrEqual(screen.getByRole("textbox").getBoundingClientRect().top);
});

// Fix round 2: in the row, each answer starts from its label's width and never wraps: "Request changes" on one line at
// the Review card's width at 1440 (about 396px free).
test("Card.Answers row keeps each label on one line", () => {
  render(
    <div style={{ width: "396px" }}>
      <Card kind="review" entering={false} waits={false}>
        <Card.Title>Add a timeout to the example runner</Card.Title>
        <Card.Answers look="row">
          <Button variant="attention-primary">Request changes</Button>
          <Button variant="attention-secondary">Comment</Button>
          <Button variant="attention-secondary">Approve</Button>
        </Card.Answers>
      </Card>
    </div>,
  );
  const change = screen.getByRole("button", { name: "Request changes" });
  expect(getComputedStyle(change).whiteSpace).toBe("nowrap");
  // One line: the boxed button's 44px; a wrapped label would make it taller.
  expect(change.getBoundingClientRect().height).toBe(44);
  expect(change.getBoundingClientRect().top).toBe(screen.getByRole("button", { name: "Approve" }).getBoundingClientRect().top);
});
