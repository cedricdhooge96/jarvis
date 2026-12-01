import { render, screen } from "@testing-library/react";
import { page } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { TextArea } from "./TextArea";

afterEach(unmountAll);

test("TextArea links its caption label and its error to the field", () => {
  const { rerender } = render(<TextArea label="What went wrong in QA2" rows={3} defaultValue="" />);
  const field = screen.getByRole("textbox", { name: "What went wrong in QA2" });
  expect(field.localName).toBe("textarea");
  expect(field.getAttribute("rows")).toBe("3");
  expect(field.hasAttribute("aria-describedby")).toBe(false);
  // The label is the `.label` caption, before the field.
  const label = field.previousElementSibling as HTMLElement;
  expect(label.localName).toBe("label");
  expect(getComputedStyle(label).textTransform).toBe("uppercase");
  // `.qa-note`: a red-bordered field, at least 64px high, that grows only downwards.
  const look = getComputedStyle(field);
  expect([look.borderTopColor, look.minHeight, look.resize, look.fontSize]).toEqual(["rgb(255, 90, 102)", "64px", "vertical", "14px"]);

  rerender(<TextArea label="What went wrong in QA2" rows={3} defaultValue="" error="Say what went wrong" />);
  const withError = screen.getByRole("textbox", { name: "What went wrong in QA2" });
  expect(withError.getAttribute("aria-invalid")).toBe("true");
  expect(document.getElementById(withError.getAttribute("aria-describedby") ?? "")?.textContent).toBe("Say what went wrong");

  // @ts-expect-error -- a caller passes no classes.
  void (<TextArea label="x" className="text-danger" />);
});

test("labelLook hidden: the field keeps its name for a screen reader, and shows no caption (a row's label names it)", () => {
  render(<TextArea label="plan-item · SKILL.md" labelLook="hidden" look="code" defaultValue="" />);
  const field = screen.getByRole("textbox", { name: "plan-item · SKILL.md" });
  const caption = field.previousElementSibling as HTMLElement;

  expect(caption.localName).toBe("label");
  expect([caption.getBoundingClientRect().width, caption.getBoundingClientRect().height].every((side) => side <= 1)).toBe(true);
});

test("TextArea's code look is prompt text: the mono face, the edge's border, tall (less so on a phone, so it fits over the Apply bar), growing downwards", async () => {
  await page.viewport(390, 844);
  const { unmount } = render(<TextArea label="SKILL.md" look="code" rows={20} defaultValue="---" />);
  const phone = getComputedStyle(screen.getByRole("textbox", { name: "SKILL.md" }));
  expect([phone.minHeight, phone.maxHeight]).toEqual(["240px", "320px"]);
  unmount();
  await page.viewport(1440, 900);
  render(<TextArea label="SKILL.md" look="code" rows={20} defaultValue="---" />);
  const field = screen.getByRole("textbox", { name: "SKILL.md" });
  const look = getComputedStyle(field);
  const mono = getComputedStyle(document.documentElement).getPropertyValue("--font-mono").trim();

  expect([look.fontFamily.split(",")[0], look.borderTopColor, look.minHeight, look.resize, look.fontSize, look.whiteSpace]).toEqual([
    mono.split(",")[0],
    "rgb(30, 58, 82)",
    "320px",
    "vertical",
    "14px",
    "pre-wrap",
  ]);
});

test("TextArea links its label and its error, and renders its adornment inside the field", () => {
  render(
    <TextArea label="Issue URL, #number, or a description" look="field" rows={4} defaultValue="" error="Request not sent: the engine stopped">
      <TextArea.Adornment>
        <button type="button" aria-label="Attach files" />
      </TextArea.Adornment>
    </TextArea>,
  );
  const field = screen.getByRole("textbox", { name: "Issue URL, #number, or a description" });
  expect(field.getAttribute("aria-invalid")).toBe("true");
  expect(document.getElementById(field.getAttribute("aria-describedby") ?? "")?.textContent).toBe("Request not sent: the engine stopped");
  // `.dialog textarea`: a line-bordered field at least 44px high, in 16px type at the normal leading.
  const look = getComputedStyle(field);
  expect([look.borderTopColor, look.minHeight, look.fontSize, look.lineHeight, look.paddingLeft]).toEqual(["rgb(30, 58, 82)", "44px", "16px", "normal", "12px"]);
  // `.text-field`: the adornment sits inside the field at its bottom right, over the resize grip,
  // so the text keeps clear of it and the field does not resize.
  // The control is the box's own child: the slot adds no element.
  const attach = screen.getByRole("button", { name: "Attach files" });
  expect(attach.parentElement).toBe(field.parentElement);
  const [box, slot] = [field.getBoundingClientRect(), attach.getBoundingClientRect()];
  expect([box.right - slot.right, box.bottom - slot.bottom]).toEqual([1, 1]);
  expect([look.resize, look.paddingRight]).toEqual(["none", "52px"]);
});

test("TextArea without an adornment is the field alone, with no resize grip (boards 4.1 and 4.2 draw none, parity M4)", () => {
  render(<TextArea label="Issue URL, #number, or a description" look="field" rows={4} defaultValue="" />);
  const field = screen.getByRole("textbox", { name: "Issue URL, #number, or a description" });
  expect(field.previousElementSibling?.localName).toBe("label");
  expect(getComputedStyle(field).resize).toBe("none");
  expect(getComputedStyle(field).paddingRight).toBe("12px");
});

test("TextArea's lines look (Paste links) shows no resize grip either (board 4.1, parity M4)", () => {
  render(<TextArea label="Links or references, one per line" look="lines" rows={3} defaultValue="" />);
  expect(getComputedStyle(screen.getByRole("textbox", { name: "Links or references, one per line" })).resize).toBe("none");
});

test("TextArea's command look is mono, wraps anywhere and grows with its text so the whole entry shows (parity judge M1)", () => {
  const entry = "pnpm exec playwright test e2e/login.spec.ts --project=chromium --reporter=line --workers=1";
  const { rerender } = render(
    <div style={{ width: 220 }}>
      <TextArea look="command" label="Always allow commands that start with" value="pnpm" onChange={() => {}} />
    </div>,
  );
  const field = screen.getByRole("textbox", { name: "Always allow commands that start with" }) as HTMLTextAreaElement;
  const oneRow = field.getBoundingClientRect().height;
  expect(getComputedStyle(field).fontFamily).toMatch(/mono/i);
  // It grows by itself, so it shows no resize grip (parity judge N1): no `resize-y` beside its `resize-none`.
  expect(getComputedStyle(field).resize).toBe("none");
  expect(field.classList.contains("resize-y")).toBe(false);

  rerender(
    <div style={{ width: 220 }}>
      <TextArea look="command" label="Always allow commands that start with" value={entry} onChange={() => {}} />
    </div>,
  );
  expect(field.getBoundingClientRect().height).toBeGreaterThan(oneRow * 2);
  expect(field.scrollHeight, "the whole text is inside the field: nothing is scrolled away").toBeLessThanOrEqual(field.clientHeight);
  expect(field.scrollWidth, "it wraps instead of running on").toBeLessThanOrEqual(field.clientWidth);
});

test("TextArea's lines look (board 4.1's Paste links): the mono face in the field's frame", () => {
  render(<TextArea label="Links or references, one per line" look="lines" rows={3} defaultValue="acme/demo#102" />);
  const field = getComputedStyle(screen.getByRole("textbox", { name: "Links or references, one per line" }));
  expect(field.fontFamily).toMatch(/mono/i);
  expect(field.borderTopColor).toBe("rgb(30, 58, 82)");
});

test("the page look (the full-prompt editor, Import's file field; parity M3): the code look with no resize grip", async () => {
  await page.viewport(1440, 900);
  render(<TextArea label="Your text" look="page" defaultValue="---" />);
  const look = getComputedStyle(screen.getByRole("textbox", { name: "Your text" }));
  expect([look.resize, look.whiteSpace, look.minHeight]).toEqual(["none", "pre-wrap", "320px"]);
});

/** What a field lets the browser do to typed text: its spellcheck, autocorrect, autocapitalize and autocomplete. */
const typingOf = (name: string) => {
  const field = screen.getByRole("textbox", { name });
  return ["spellcheck", "autocorrect", "autocapitalize", "autocomplete"].map((attribute) => field.getAttribute(attribute));
};

// Issue #11: a Mac's text field turns `--` into a long dash and corrects words. A field of words a machine reads (a
// command, a Part's checks, an agent's instructions, a prompt, links) turns that help off; prose (a QA note, the
// draft's What) keeps it.
test("a field of words a machine reads turns the browser's spelling help off; prose keeps it", () => {
  render(
    <>
      {(["command", "field", "page", "code", "lines"] as const).map((look) => (
        <TextArea key={look} look={look} label={`A ${look} field`} defaultValue="" />
      ))}
      <TextArea label="What went wrong" defaultValue="" />
      <TextArea look="field" label="What" typing="prose" defaultValue="" />
      <TextArea look="field" label="Checks" spellCheck defaultValue="" />
    </>,
  );
  for (const look of ["command", "field", "page", "code", "lines"]) {
    expect(typingOf(`A ${look} field`), look).toEqual(["false", "off", "off", "off"]);
  }
  expect(typingOf("What went wrong")).toEqual([null, null, null, null]);
  expect(typingOf("What")).toEqual([null, null, null, null]);
  // A caller's own attribute wins over the look's.
  expect(typingOf("Checks")).toEqual(["true", "off", "off", "off"]);
});
