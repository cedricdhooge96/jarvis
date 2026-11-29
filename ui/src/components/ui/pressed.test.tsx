import { render, screen } from "@testing-library/react";
import type { ReactElement } from "react";
import { cdp, userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../../index.css";
import type { CellSub, CellWord } from "../../model/cell";
import { contrast } from "../../test-support/contrast";
import { unmountAll } from "../test-support";
import { ApplyBar } from "./ApplyBar";
import { Badge } from "./Badge";
import { Button, type ButtonProps } from "./Button";
import { FileChip } from "./FileChip";
import { FilePicker } from "./FilePicker";
import { FoldToggle } from "./FoldToggle";
import { HeadToggle } from "./HeadToggle";
import { HexCell } from "./HexCell";
import { IconButton } from "./IconButton";
import { ListRow } from "./ListRow";
import { OptionRow } from "./OptionRow";
import { PRESSED } from "./pressed";
import { ChoiceCards } from "./ChoiceCards";
import { Pressable } from "./Pressable";
import { QaTest } from "./QaTest";
import { SectionNav } from "./SectionNav";
import { FilterBar } from "./FilterBar";
import { Segmented } from "./Segmented";
import { SettingRow } from "./SettingRow";
import { Stepper } from "./Stepper";
import { Switch } from "./Switch";
import { Tabs } from "./Tabs";
import { TextLink } from "./TextLink";

/*
 * The pressed look (`pressed.ts`, the `pressed` variant in `index.css`): what a control shows while
 * a finger or the mouse holds it down. A phone shows no hover and no focus ring for a tap, so this is
 * its one sign that a press landed. Each press here is a real pointer press through the browser
 * (CDP), so the pointer is over the control too: the pressed look must win over the hover look.
 */

const ACCENT = "rgb(79, 216, 255)";
const ACCENT_HOVER = "rgb(155, 232, 255)";
const ON_FILL = "rgb(5, 9, 15)";
const PRESSED_STEP = "rgb(223, 248, 255)";
const PRESSED_TINT = "rgb(16, 48, 62)";
const DANGER = "rgb(255, 90, 102)";
const ATTENTION = "rgb(242, 184, 75)";
const SUCCESS = "rgb(91, 227, 154)";
const VIOLET = "rgb(195, 155, 255)";

type Look = { background: string; border: string; color: string };

function lookOf(element: Element): Look {
  const style = getComputedStyle(element);
  return { background: style.backgroundColor, border: style.borderTopColor, color: style.color };
}

/** The element's centre in the top page's coordinates, where CDP's pointer lives. */
function centreOf(element: Element): { x: number; y: number } {
  const frame = window.frameElement?.getBoundingClientRect() ?? { x: 0, y: 0 };
  const box = element.getBoundingClientRect();
  return { x: frame.x + box.x + box.width / 2, y: frame.y + box.y + box.height / 2 };
}

/** Holds the left button down on `element` (pointer down, not up), reads `read`, then lets go away from it. */
async function whilePressed<T>(element: Element, read: () => T | Promise<T>): Promise<T> {
  const session = cdp();
  const { x, y } = centreOf(element);
  await session.send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
  await session.send("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "left", clickCount: 1 });
  try {
    return await read();
  } finally {
    await session.send("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "left", clickCount: 1 });
    // Away to the window's far corner: the controls under test sit at its top left.
    const away = centreOf(document.documentElement);
    await session.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: away.x * 2 - 1, y: away.y * 2 - 1 });
  }
}

/** The colour of every element inside `root` (itself too) that holds words of its own. */
function wordColoursIn(root: Element): Record<string, string> {
  const holders = [root, ...root.querySelectorAll("*")].filter((element) =>
    [...element.childNodes].some((node) => node.nodeType === Node.TEXT_NODE && (node.textContent ?? "").trim() !== ""),
  );
  return Object.fromEntries(holders.map((element) => [(element.textContent ?? "").trim().slice(0, 24), getComputedStyle(element).color]));
}

afterEach(unmountAll);

/** The sixteen states of board 0.1, each with its second word where it has one. */
const HEX_STATES: [CellWord, CellSub | null][] = [
  ["START?", null],
  ["QUESTION", null],
  ["PERMISSION", null],
  ["PLAN", null],
  ["QA", null],
  ["MERGE?", null],
  ["MACHINE DOWN", null],
  ["BLOCKED", null],
  ["STARTING", null],
  ["WORKING", "BUILDING"],
  ["PR · CI", null],
  ["ON OTHERS", "REVIEWER"],
  ["HELD", "USAGE"],
  ["TODO", null],
  ["MERGED", null],
  ["SKIPPED", null],
];

describe("Button", () => {
  const VARIANTS: { variant: NonNullable<ButtonProps["variant"]>; pressed: Partial<Look> }[] = [
    { variant: "primary", pressed: { background: PRESSED_STEP, border: PRESSED_STEP, color: ON_FILL } },
    { variant: "secondary", pressed: { background: ACCENT, border: ACCENT, color: ON_FILL } },
    { variant: "ghost", pressed: { background: ACCENT, color: ON_FILL } },
    { variant: "link", pressed: { background: ACCENT, color: ON_FILL } },
    { variant: "attention", pressed: { background: ATTENTION, border: PRESSED_STEP, color: ON_FILL } },
    { variant: "attention-primary", pressed: { background: PRESSED_STEP, border: PRESSED_STEP, color: ON_FILL } },
    { variant: "attention-secondary", pressed: { background: ATTENTION, border: PRESSED_STEP, color: ON_FILL } },
    { variant: "dim", pressed: { background: ACCENT, border: ACCENT, color: ON_FILL } },
    { variant: "danger", pressed: { background: DANGER, border: DANGER, color: ON_FILL } },
    { variant: "plan", pressed: { background: VIOLET, border: VIOLET, color: ON_FILL } },
  ];

  for (const { variant, pressed } of VARIANTS) {
    test(`${variant}: a press shows its pressed look over its hover look, and its rest look comes back`, async () => {
      render(<Button variant={variant}>Retry</Button>);
      const button = screen.getByRole("button", { name: "Retry" });
      const rest = lookOf(button);
      await userEvent.hover(button);
      const hover = lookOf(button);
      const held = await whilePressed(button, () => lookOf(button));
      expect(held).toMatchObject(pressed);
      expect(held).not.toEqual(rest);
      expect(held).not.toEqual(hover);
      expect(lookOf(button)).toEqual(rest);
    });
  }

  test("each variant's recipe holds its pressed look whole, from the one shared map", () => {
    render(
      <>
        {VARIANTS.map(({ variant }) => (
          <Button key={variant} variant={variant}>
            {variant}
          </Button>
        ))}
      </>,
    );
    const looks: Record<string, string> = {
      primary: PRESSED.filled,
      secondary: PRESSED.accent,
      ghost: PRESSED.accent,
      link: PRESSED.accent,
      attention: PRESSED.attention,
      "attention-primary": PRESSED.filled,
      "attention-secondary": PRESSED.attention,
      dim: PRESSED.accent,
      danger: PRESSED.danger,
      plan: PRESSED.plan,
    };
    for (const { variant } of VARIANTS) {
      expect(screen.getByRole("button", { name: variant }).className, variant).toContain(looks[variant]);
    }
  });

  test("a disabled or aria-disabled button keeps its disabled look under a press", async () => {
    render(
      <>
        <Button disabled>Rescan</Button>
        <Button variant="primary" aria-disabled="true">
          Pair
        </Button>
        <Button variant="danger" disabled>
          Stop
        </Button>
      </>,
    );
    for (const name of ["Rescan", "Pair", "Stop"]) {
      const button = screen.getByRole("button", { name });
      const rest = lookOf(button);
      expect(await whilePressed(button, () => lookOf(button)), name).toEqual(rest);
    }
  });
});

/** One control: how it renders, the element a finger presses, the element whose look shows the press, and that look. */
type Case = { name: string; ui: ReactElement; press(): Element; shows?(): Element; pressed: Partial<Look> };

/** The Apply bar with one change, in a mode. */
function applyBar(mode: "staged" | "applied"): ReactElement {
  return (
    <ApplyBar
      mode={mode}
      heading={mode === "staged" ? "1 change not applied" : "1 change applied"}
      changes={[{ label: "Max ratings", from: "8", to: "12", consequence: null, gone: false }]}
      notes={[]}
      busy={false}
      undoable
      onApply={() => undefined}
      onDiscard={() => undefined}
      onUndo={() => undefined}
    />
  );
}

/** Settings' sections, one staged, one that needs you, one read only, one current or none. */
function sectionNav(look: "rail" | "list", current: "limits" | null): ReactElement {
  return (
    <SectionNav
      look={look}
      current={current}
      onOpen={() => undefined}
      search={{ value: "", onChange: () => undefined }}
      changed={{ count: 2, current: false, onOpen: () => undefined }}
      rows={[
        { id: "limits", group: "RUNNING", label: "Limits and usage", state: "2 agents", tone: "plain", mark: "staged", staged: 1 },
        { id: "hosts", group: "WORKSPACE", label: "Machines", state: "box unreachable", tone: "danger", mark: "needs", staged: 0 },
        { id: "remote", group: "ACCESS", label: "Remote HUD", state: "on", tone: "good", mark: "readOnly", staged: 0 },
      ]}
    />
  );
}

const button = (name: string) => () => screen.getByRole("button", { name });
const boxIn = (name: string) => () => screen.getByRole("button", { name }).firstElementChild!;

const CASES: Case[] = [
  { name: "IconButton", ui: <IconButton aria-label="Settings" icon="⚙" />, press: button("Settings"), pressed: { background: ACCENT, border: ACCENT, color: ON_FILL } },
  {
    name: "OptionRow",
    ui: (
      <OptionRow letter="A" recommended={false} chosen={false}>
        Yes
      </OptionRow>
    ),
    press: button("A Yes"),
    pressed: { background: PRESSED_TINT, border: ACCENT_HOVER },
  },
  {
    name: "OptionRow, recommended",
    ui: (
      <OptionRow letter="A" recommended chosen={false}>
        Yes
      </OptionRow>
    ),
    press: () => screen.getByRole("button"),
    pressed: { background: PRESSED_TINT, border: ACCENT_HOVER },
  },
  {
    name: "Segmented, an unchecked option",
    ui: <Segmented label="Conflict" value="ask" options={[{ value: "ask", label: "Ask" }, { value: "wait", label: "Wait" }]} onValueChange={() => undefined} />,
    press: () => screen.getByRole("radio", { name: "Wait" }),
    pressed: { background: ACCENT, border: ACCENT, color: ON_FILL },
  },
  {
    name: "FilterBar, an unchecked option",
    ui: <FilterBar label="Show" value="all" options={[{ value: "all", label: "All", tone: "live" }, { value: "b1", label: "epic #40 · 4/9", tone: "live" }]} onValueChange={() => undefined} />,
    press: () => screen.getByRole("radio", { name: "epic #40 · 4/9" }),
    pressed: { background: ACCENT, border: ACCENT, color: ON_FILL },
  },
  {
    name: "Switch",
    ui: <Switch checked={false} label="Remote HUD" detail="the HUD in a browser" onCheckedChange={() => undefined} />,
    press: () => screen.getByRole("switch"),
    pressed: { background: PRESSED_TINT, border: ACCENT_HOVER },
  },
  {
    name: "Stepper's plus",
    ui: (
      <Stepper value={2} min={1} max={4} onChange={() => undefined} label="Agents">
        <Stepper.Minus aria-label="Fewer agents" />
        <Stepper.Value name="maxWorkers" />
        <Stepper.Plus aria-label="More agents" />
      </Stepper>
    ),
    press: button("More agents"),
    pressed: { background: ACCENT, color: ON_FILL },
  },
  {
    name: "FoldToggle's box",
    ui: <FoldToggle expanded={false} onToggle={() => undefined} label="Show history" controls="lines" />,
    press: button("Show history"),
    shows: boxIn("Show history"),
    pressed: { background: ACCENT, border: ACCENT, color: ON_FILL },
  },
  {
    name: "HeadToggle's box, open",
    ui: (
      <HeadToggle expanded onToggle={() => undefined} aria-label="Message gh-101" controls="composer">
        Message
      </HeadToggle>
    ),
    press: button("Message gh-101"),
    shows: boxIn("Message gh-101"),
    pressed: { background: ACCENT, border: ACCENT, color: ON_FILL },
  },
  {
    name: "ListRow.Head",
    ui: (
      <ListRow expanded={false} onToggle={() => undefined} folding={false}>
        <ListRow.Head heading="Choice" relay="sent" answer="B" aria-label="Choice B" />
        <ListRow.Detail>detail</ListRow.Detail>
      </ListRow>
    ),
    press: button("Choice B"),
    pressed: { background: PRESSED_TINT },
  },
  {
    name: "QaTest.Shut",
    ui: (
      <QaTest>
        <QaTest.Shut testId="T1" title="Opens" verdict={null} failNote={null} />
      </QaTest>
    ),
    press: () => screen.getByRole("button"),
    pressed: { background: PRESSED_TINT, border: ACCENT_HOVER },
  },
  {
    name: "QaTest.Shut, failed",
    ui: (
      <QaTest>
        <QaTest.Shut testId="T2" title="Saves" verdict="fail" failNote="the row stays" />
      </QaTest>
    ),
    press: () => screen.getByRole("button"),
    pressed: { background: PRESSED_TINT, border: ACCENT_HOVER },
  },
  {
    name: "QaTest.Shut, passed",
    ui: (
      <QaTest>
        <QaTest.Shut testId="T3" title="Opens" verdict="pass" failNote={null} />
      </QaTest>
    ),
    press: () => screen.getByRole("button"),
    pressed: { background: PRESSED_TINT, border: ACCENT_HOVER },
  },
  {
    name: "QaTest.Verdict Pass, unmarked",
    ui: <QaTest.Verdict verdict="pass" pressed={false} />,
    press: button("Pass"),
    pressed: { background: SUCCESS, border: SUCCESS, color: ON_FILL },
  },
  {
    name: "QaTest.Verdict Fail, unmarked",
    ui: <QaTest.Verdict verdict="fail" pressed={false} />,
    press: button("Fail"),
    pressed: { background: DANGER, border: DANGER, color: ON_FILL },
  },
  {
    name: "QaTest.Verdict Pass, marked",
    ui: <QaTest.Verdict verdict="pass" pressed />,
    press: button("Pass"),
    pressed: { background: PRESSED_STEP, border: PRESSED_STEP, color: ON_FILL },
  },
  {
    name: "Badge",
    ui: <Badge link={{ label: "PR #120 (components, merged)", url: "https://example.test/pr/120" }} open={() => undefined} />,
    press: () => screen.getByRole("link"),
    pressed: { background: PRESSED_TINT, border: ACCENT_HOVER },
  },
  {
    name: "TextLink",
    ui: (
      <p>
        in <TextLink href="https://example.test/demo" open={() => undefined}>acme/demo</TextLink>
      </p>
    ),
    press: () => screen.getByRole("link"),
    pressed: { background: ACCENT, color: ON_FILL },
  },
  {
    name: "FilePicker.Trigger",
    ui: (
      <FilePicker accept=".png" multiple onFiles={() => undefined}>
        <FilePicker.Trigger aria-label="Attach files" />
      </FilePicker>
    ),
    press: button("Attach files"),
    pressed: { background: ACCENT, color: ON_FILL },
  },
  {
    name: "FileChip.Remove",
    ui: (
      <FileChip name="shot.png" kind="image" status="12 KB">
        <FileChip.Remove name="shot.png" />
      </FileChip>
    ),
    press: button("Remove shot.png"),
    pressed: { background: DANGER, color: ON_FILL },
  },
  {
    name: "a ChoiceCards card",
    ui: <ChoiceCards label="Source" value="epic" options={[{ value: "epic", title: "Epic", detail: "Every sub-issue" }, { value: "list", title: "Hand-picked", detail: "A list of issues" }]} onValueChange={() => {}} />,
    press: () => screen.getByRole("radio", { name: /^Hand-picked/ }),
    pressed: { background: PRESSED_TINT, border: ACCENT_HOVER },
  },
  // Every state of board 0.1 (Task 15): the hex takes the pressed tint over its state's fill, and every ink on it
  // (the word, the muted sub-word, the line under it) keeps 4.5:1 on the tint.
  ...HEX_STATES.map(([word, sub]) => ({
    name: `a ${word} hex`,
    ui: (
      <HexCell state={{ word, sub, badge: null }} style={{ "--x": "0px", "--y": "0px" }}>
        <Pressable variant="hex">
          <HexCell.Word>{word}</HexCell.Word>
          {sub === null ? null : <HexCell.Sub tone={sub === "?" ? "ink" : "muted"}>{sub}</HexCell.Sub>}
          <span>demo-101</span>
        </Pressable>
      </HexCell>
    ),
    press: () => screen.getByRole("button"),
    pressed: { background: PRESSED_TINT },
  })),
  {
    name: "the add tile",
    ui: (
      <HexCell kind="add" style={{ "--x": "0px", "--y": "0px" }}>
        <Pressable variant="hex">ADD</Pressable>
      </HexCell>
    ),
    press: button("ADD"),
    pressed: { background: PRESSED_TINT },
  },
  {
    name: "a section row in the rail, one that needs you",
    ui: sectionNav("rail", "limits"),
    press: () => document.querySelector("[data-section=hosts]")!,
    pressed: { background: PRESSED_TINT, border: ACCENT_HOVER },
  },
  {
    name: "the current section row in the rail",
    ui: sectionNav("rail", "limits"),
    press: () => document.querySelector("[data-section=limits]")!,
    pressed: { background: PRESSED_STEP },
  },
  {
    name: "a staged section card in the phone's list",
    ui: sectionNav("list", null),
    press: () => document.querySelector("[data-section=limits]")!,
    pressed: { background: PRESSED_TINT, border: ACCENT_HOVER },
  },
  {
    name: "Changed from default",
    ui: sectionNav("rail", "limits"),
    press: () => document.querySelector("[data-section=changed]")!,
    pressed: { background: PRESSED_TINT, border: ACCENT_HOVER },
  },
  {
    name: "a staged setting's link row (Changed and Search)",
    ui: <SettingRow label="Conflicts" mark="set here → default" tone="staged" crumb="REPOSITORIES › acme/demo" onOpen={() => undefined} />,
    press: () => document.querySelector("button")!,
    pressed: { background: PRESSED_TINT, border: ACCENT_HOVER },
  },
  {
    name: "the Apply bar's Discard",
    ui: applyBar("staged"),
    press: () => document.querySelector("[data-action=discard-settings]")!,
    pressed: { background: ATTENTION, border: PRESSED_STEP, color: ON_FILL },
  },
  {
    name: "the Apply bar's Apply",
    ui: applyBar("staged"),
    press: () => document.querySelector("[data-action=apply-settings]")!,
    pressed: { background: PRESSED_STEP, border: PRESSED_STEP, color: ON_FILL },
  },
  {
    name: "the Apply bar's Undo",
    ui: applyBar("applied"),
    press: () => document.querySelector("[data-action=undo-settings]")!,
    pressed: { background: SUCCESS, border: SUCCESS, color: ON_FILL },
  },
  {
    name: "a tab that is not selected",
    ui: (
      <Tabs
        label="Repositories"
        value="acme/demo"
        options={[
          { value: "acme/demo", label: "acme/demo" },
          { value: "acme/api", label: "acme/api" },
        ]}
        onValueChange={() => undefined}
      />
    ),
    press: () => screen.getByRole("tab", { name: "acme/api" }),
    pressed: { background: ACCENT, border: ACCENT, color: ON_FILL },
  },
];

describe("every other interactive primitive", () => {
  for (const { name, ui, press, shows = press, pressed } of CASES) {
    test(`${name}: a press shows its pressed look, and its rest look comes back`, async () => {
      render(ui);
      const rest = lookOf(shows());
      const held = await whilePressed(press(), () => lookOf(shows()));
      expect(held).toMatchObject(pressed);
      expect(held).not.toEqual(rest);
      if (pressed.background === PRESSED_TINT) {
        // Every word on the pressed tint stays readable: 4.5:1 at least (WCAG AA).
        const words = await whilePressed(press(), () => wordColoursIn(shows()));
        for (const [text, colour] of Object.entries(words)) {
          expect(contrast(colour, PRESSED_TINT), `"${text}" in ${colour} on the pressed tint`).toBeGreaterThanOrEqual(4.5);
        }
      }
      // A hex fades back over its 160ms transition.
      await expect.poll(() => lookOf(shows())).toEqual(rest);
    });
  }

  test("a disabled control keeps its look under a press: an option row, a stepper at its bound, the paperclip", async () => {
    render(
      <>
        <OptionRow letter="A" recommended={false} chosen={false} disabled>
          Yes
        </OptionRow>
        <Stepper value={1} min={1} max={4} onChange={() => undefined} label="Agents">
          <Stepper.Minus aria-label="Fewer agents" />
          <Stepper.Value name="maxWorkers" />
          <Stepper.Plus aria-label="More agents" />
        </Stepper>
        <FilePicker accept=".png" multiple onFiles={() => undefined}>
          <FilePicker.Trigger aria-label="Attach files" disabled />
        </FilePicker>
        <Switch checked={false} label="Remote HUD" onCheckedChange={() => undefined} disabled />
      </>,
    );
    for (const control of [screen.getByRole("button", { name: "A Yes" }), screen.getByRole("button", { name: "Fewer agents" }), screen.getByRole("button", { name: "Attach files" }), screen.getByRole("switch")]) {
      const rest = lookOf(control);
      expect(await whilePressed(control, () => lookOf(control)), control.textContent ?? "").toEqual(rest);
    }
  });
});

test("hover still shows where a mouse hovers: a link and a button take their hover colours (the phone e2e pins that they do not on touch)", async () => {
  render(
    <p>
      in <TextLink href="https://example.test/demo" open={() => undefined}>acme/demo</TextLink> <Button>Retry</Button>
    </p>,
  );
  await userEvent.hover(screen.getByRole("link"));
  expect(getComputedStyle(screen.getByRole("link")).color).toBe(ACCENT_HOVER);
  await userEvent.hover(screen.getByRole("button", { name: "Retry" }));
  expect(getComputedStyle(screen.getByRole("button", { name: "Retry" })).borderTopColor).toBe(ACCENT_HOVER);
});

test("an aria-disabled hex keeps its look under a press", async () => {
  render(
    <HexCell state={{ word: "PR · CI", sub: null, badge: null }} style={{ "--x": "0px", "--y": "0px" }}>
      <Pressable variant="hex" aria-disabled="true">
        REVIEW
      </Pressable>
    </HexCell>,
  );
  const hex = screen.getByRole("button", { name: "REVIEW" });
  // The pointer is over it, so its hover fill may fade in; the pressed tint never comes.
  expect((await whilePressed(hex, () => lookOf(hex))).background).not.toBe(PRESSED_TINT);
});

test("a held hex glows in accent-hover around its cell, so the press shows on a cell with no ring too", async () => {
  render(
    <HexCell state={{ word: "PR · CI", sub: null, badge: null }} style={{ "--x": "0px", "--y": "0px" }}>
      <Pressable variant="hex">REVIEW</Pressable>
    </HexCell>,
  );
  const hex = screen.getByRole("button", { name: "REVIEW" });
  const cell = hex.parentElement!;
  // A PR · CI cell draws no ring, and the hex never scales: the glow shows the press.
  expect(getComputedStyle(hex).transform).toBe("none");
  const filter = await whilePressed(hex, () => getComputedStyle(cell).filter);
  expect(filter).toContain(ACCENT_HOVER);
  await expect.poll(() => getComputedStyle(cell).filter).toBe("none");
});

// The hex has no border: its outline turns too, over the state's ring, a colour and not a scale, so the press shows
// on any fill, selected or not (Task 15: the frame's outline in place of the old ring band).
test("a held hex's outline turns accent-hover over its state's ring, selected or not", async () => {
  for (const selected of [false, true]) {
    render(
      <HexCell state={{ word: "QUESTION", sub: null, badge: null }} selected={selected} data-testid="cell" style={{ "--x": "0px", "--y": "0px" }}>
        <Pressable variant="hex">ASK</Pressable>
      </HexCell>,
    );
    const outline = screen.getByTestId("cell").querySelector(".cell-outline")!;
    const ring = screen.getByTestId("cell").querySelector(".cell-ring")!;
    const held = await whilePressed(screen.getByRole("button"), () => [getComputedStyle(outline).stroke, getComputedStyle(ring).stroke]);
    expect(held, `selected: ${selected}`).toEqual([ACCENT_HOVER, ATTENTION]);
    unmountAll();
  }
});

test("the pressed look is a colour only: it does not move, so reduced motion needs no rule of its own", async () => {
  render(
    <HexCell state={{ word: "PR · CI", sub: null, badge: null }} style={{ "--x": "0px", "--y": "0px" }}>
      <Pressable variant="hex">REVIEW</Pressable>
    </HexCell>,
  );
  render(<Button>Retry</Button>);
  for (const control of [screen.getByRole("button", { name: "REVIEW" }), screen.getByRole("button", { name: "Retry" })]) {
    const rest = getComputedStyle(control).transform;
    // The hex colours at once on a press (no fade in), so a quick tap shows the whole of it.
    expect(await whilePressed(control, () => [getComputedStyle(control).transform, getComputedStyle(control).transitionDuration])).toEqual([rest, "0s"]);
  }
});

