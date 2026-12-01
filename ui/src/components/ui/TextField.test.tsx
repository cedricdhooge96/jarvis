import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { TextField } from "./TextField";

afterEach(unmountAll);

test("TextField links its label and its error, and renders its adornment inside the field", () => {
  const { rerender } = render(<TextField label="claude path" name="claude" defaultValue="" />);
  const field = screen.getByRole("textbox", { name: "claude path" });
  expect(field.getAttribute("name")).toBe("claude");
  // No error, no description; no adornment, no box around the input.
  expect(field.hasAttribute("aria-describedby")).toBe(false);
  expect(field.hasAttribute("aria-invalid")).toBe(false);
  expect(field.previousElementSibling?.localName).toBe("label");

  rerender(
    <TextField label="claude path" name="claude" defaultValue="" error="Not an executable">
      <TextField.Adornment>
        <button type="button" aria-label="Attach a file" />
      </TextField.Adornment>
    </TextField>,
  );
  const withError = screen.getByRole("textbox", { name: "claude path" });
  expect(withError.getAttribute("aria-invalid")).toBe("true");
  const described = withError.getAttribute("aria-describedby") ?? "";
  expect(document.getElementById(described)?.textContent).toBe("Not an executable");
  // The adornment sits in the field's box, beside the input.
  const attach = screen.getByRole("button", { name: "Attach a file" });
  const box = withError.parentElement;
  expect(box?.contains(attach)).toBe(true);
  const [input, slot] = [withError.getBoundingClientRect(), attach.getBoundingClientRect()];
  expect(slot.left).toBeGreaterThanOrEqual(input.right - 1);
});

test("TextField's box holds a hidden label, the input and the adornment, and takes the attach scope", () => {
  render(
    <TextField label="Free answer" labelLook="hidden" name="answer" box={{ "data-attach-scope": "question:acme-demo-101-3" }}>
      <TextField.Adornment>
        <button type="button" aria-label="Attach files" />
      </TextField.Adornment>
    </TextField>,
  );
  const field = screen.getByRole("textbox", { name: "Free answer" });
  const box = field.parentElement!;
  // Label, input and paperclip as its own children, no wrapper between.
  expect([...box.children].map((child) => child.localName)).toEqual(["label", "input", "button"]);
  expect(box.dataset.attachScope).toBe("question:acme-demo-101-3");
});

test("TextField's hidden label still names the field", () => {
  render(<TextField label="Free answer" labelLook="hidden" name="answer" />);
  const field = screen.getByRole("textbox", { name: "Free answer" });
  const label = field.previousElementSibling as HTMLElement;
  expect(label.getBoundingClientRect().width).toBeLessThanOrEqual(1);
});

test("TextField keeps the UA's normal leading, not the body's 1.5 (Ruling 5d)", () => {
  render(<TextField label="Message gh-101" labelLook="hidden" defaultValue="Keep the old label" />);
  const field = screen.getByRole("textbox", { name: "Message gh-101" });

  expect(getComputedStyle(field).lineHeight).toBe("normal");
});

test("TextField's line look is the start screen's scope line: 48px tall in the mono face, its column's width", () => {
  render(
    <div className="flex w-[500px] flex-col">
      <TextField label="Epic" look="line" placeholder="owner/repo#n or issue URL" />
    </div>,
  );
  const field = screen.getByRole("textbox", { name: "Epic" });
  const style = getComputedStyle(field);

  expect([style.minHeight, style.padding, style.fontSize, field.getBoundingClientRect().width]).toEqual(["48px", "10px 12px", "16px", 500]);
  expect(style.fontFamily).toMatch(/^"Share Tech Mono"/);
  expect(getComputedStyle(field, "::placeholder").color).toBe("rgb(143, 166, 186)");

  void (
    // @ts-expect-error -- a line takes no adornment: it is never boxed.
    <TextField label="Epic" look="line">
      <TextField.Adornment>
        <button type="button" aria-label="Attach a file" />
      </TextField.Adornment>
    </TextField>
  );
  // @ts-expect-error -- nor the box's attach scope.
  void (<TextField label="Epic" look="line" box={{ "data-attach-scope": "start" }} />);
});

test("a disabled TextField mutes its text and says so to the pointer", () => {
  render(
    <>
      <TextField label="live" defaultValue="18765" />
      <TextField label="locked" defaultValue="18765" disabled />
    </>,
  );
  const [live, locked] = [screen.getByRole("textbox", { name: "live" }), screen.getByRole("textbox", { name: "locked" })];
  expect(getComputedStyle(locked).color).not.toBe(getComputedStyle(live).color);
  expect(getComputedStyle(locked).cursor).toBe("not-allowed");
  expect(getComputedStyle(live).cursor).not.toBe("not-allowed");
});

test("TextField's command look is the own frame in the mono face, and says why a value is refused", () => {
  render(<TextField look="command" label="Always allow commands that start with" defaultValue="npm run" error="Keep the start of the command." />);
  const field = screen.getByRole("textbox", { name: "Always allow commands that start with" });
  expect(getComputedStyle(field).fontFamily).toMatch(/mono/i);
  expect(field.getAttribute("aria-invalid")).toBe("true");
  expect(document.getElementById(field.getAttribute("aria-describedby") ?? "")?.textContent).toBe("Keep the start of the command.");
});

// Board 5.16's thresholds (P3 Task 17): "[80] %", a small field in the mono face, its figures centred.
test("a number field is narrow, mono and centred", () => {
  render(<TextField look="number" label="Hold all starts above, in percent" labelLook="hidden" inputMode="numeric" value="95" onChange={() => {}} />);
  const field = screen.getByRole("textbox", { name: "Hold all starts above, in percent" });
  expect(field.getBoundingClientRect().width).toBe(80);
  expect(getComputedStyle(field).textAlign).toBe("center");
  expect(getComputedStyle(field).fontFamily).toContain("Share Tech Mono");
});

test("TextField.Unit names a number field's unit in the mono face (board 5.16: [80] %, [10] Items)", () => {
  render(
    <>
      <TextField look="number" label="Hold above" labelLook="hidden" defaultValue="95" />
      <TextField.Unit>%</TextField.Unit>
    </>,
  );
  const unit = screen.getByText("%");
  expect(unit).toHaveAttribute("data-part", "unit");
  expect(getComputedStyle(unit).fontFamily).toBe(getComputedStyle(screen.getByRole("textbox")).fontFamily);
  expect(getComputedStyle(unit).fontSize).toBe("14px");
});

/** What a field lets the browser do to typed text: its spellcheck, autocorrect, autocapitalize and autocomplete. */
const typingOf = (name: string) => {
  const field = screen.getByRole("textbox", { name });
  return ["spellcheck", "autocorrect", "autocapitalize", "autocomplete"].map((attribute) => field.getAttribute(attribute));
};
const VERBATIM = ["false", "off", "off", "off"];
const PROSE = [null, null, null, null];

// Issue #11: a Mac's text field turns `--` into a long dash and corrects words. A field of words a machine reads (a
// command, a path, a folder, a login, a port, a code) turns that help off; a prose field (a title, a search) keeps it.
test("a field of words a machine reads turns the browser's spelling help off; a prose field keeps it", () => {
  render(
    <>
      {(["line", "code", "command", "number"] as const).map((look) => (
        <TextField key={look} look={look} label={`A ${look} field`} defaultValue="" />
      ))}
      <TextField label="Title" defaultValue="" />
      <TextField label="SSH alias" typing="verbatim" defaultValue="" />
      <TextField look="line" label="Focus" typing="prose" defaultValue="" />
    </>,
  );
  for (const look of ["line", "code", "command", "number"]) {
    expect(typingOf(`A ${look} field`), look).toEqual(VERBATIM);
  }
  expect(typingOf("Title")).toEqual(PROSE);
  expect(typingOf("SSH alias")).toEqual(VERBATIM);
  expect(typingOf("Focus")).toEqual(PROSE);
});

test("a caller's own typing attribute wins over the field's", () => {
  render(<TextField look="code" label="Pairing code" autoCapitalize="characters" autoComplete="one-time-code" defaultValue="" />);
  expect(typingOf("Pairing code")).toEqual(["false", "off", "characters", "one-time-code"]);
});
