import { render, screen, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { FileChip } from "./FileChip";
import { ImageViewer } from "./ImageViewer";

afterEach(unmountAll);

test("FileChip shows a picked file's name and size, and its Remove is named after the file", async () => {
  const removed: string[] = [];
  render(
    <FileChip.List aria-label="Files to send">
      <FileChip name="shot.png" kind="image" status="9 B">
        <FileChip.Remove name="shot.png" data-key="1" onClick={() => removed.push("shot.png")} />
      </FileChip>
    </FileChip.List>,
  );
  render(
    <FileChip.List aria-label="Files uploading">
      <FileChip name="spec.pdf" kind="file" status="uploading" uploading />
    </FileChip.List>,
  );
  const shot = within(screen.getByRole("list", { name: "Files to send" })).getByRole("listitem");
  const spec = within(screen.getByRole("list", { name: "Files uploading" })).getByRole("listitem");

  expect(shot.querySelector("svg")?.getAttribute("aria-hidden")).toBe("true");
  // The chip's own parts: its name (a stem and an extension inside) and its size.
  const [name, size] = [...shot.querySelectorAll<HTMLElement>(":scope > span:not([role=tooltip])")];
  expect([name?.textContent, name?.title, size?.textContent]).toEqual(["shot.png", "shot.png", "9 B"]);
  // At least 44px tall: with its 42px Remove inside the 3px padding a chip stands 50px, without it
  // 44px; on the phone its Remove is 44px, a touch target, so it stands 52px.
  const heights = () => [shot.getBoundingClientRect().height, spec.getBoundingClientRect().height];
  await atWindow(DESKTOP_WINDOW, () => expect(heights()).toEqual([50, 44]));
  await atWindow(PHONE_WINDOW, () => expect(heights()).toEqual([52, 44]));
  expect(getComputedStyle(name!).fontFamily).toMatch(/Share Tech Mono/);
  await userEvent.click(within(shot).getByRole("button", { name: "Remove shot.png" }));
  expect(removed).toEqual(["shot.png"]);

  // An uploading file has no Remove, and says so.
  expect(within(spec).queryByRole("button")).toBeNull();
  expect(spec.textContent).toBe("spec.pdfuploading");
  expect(getComputedStyle(spec).borderColor).not.toBe(getComputedStyle(shot).borderColor);
});

test("FileChip shows a picked picture's thumbnail in place of its icon, its name, size and Remove still on the chip", async () => {
  const canvas = new OffscreenCanvas(20, 10);
  canvas.getContext("2d")!.fillRect(0, 0, 20, 10);
  const src = URL.createObjectURL(await canvas.convertToBlob({ type: "image/png" }));
  render(
    <FileChip.List aria-label="Files to send">
      <FileChip name="shot.png" kind="image" status="9 B" thumbnail={<ImageViewer src={src} name="shot.png" size="chip" />}>
        <FileChip.Remove name="shot.png" />
      </FileChip>
    </FileChip.List>,
  );
  const chip = screen.getByRole("listitem");

  const view = within(chip).getByRole("button", { name: "View shot.png" });
  expect(chip.firstElementChild).toBe(view);
  expect(chip.querySelector(":scope > svg")).toBeNull();
  // Its spans but the tooltips of its thumbnail and Remove.
  const [name, size] = [...chip.querySelectorAll(":scope > span:not([role=tooltip])")];
  expect([name?.textContent, size?.textContent]).toEqual(["shot.png", "9 B"]);
  // The 44px thumbnail stands the chip 52px on a desktop and a phone; Remove keeps its row.
  const remove = within(chip).getByRole("button", { name: "Remove shot.png" });
  const heights = () => [chip.getBoundingClientRect().height, view.getBoundingClientRect().height, remove.getBoundingClientRect().height];
  await atWindow(DESKTOP_WINDOW, () => expect(heights()).toEqual([52, 44, 42]));
  await atWindow(PHONE_WINDOW, () => expect(heights()).toEqual([52, 44, 44]));
});

test("a chip's Remove shows its name as a tooltip under a hovering mouse (spec item 11)", async () => {
  render(
    <FileChip.List aria-label="Picked files">
      <FileChip name="shot.png" kind="image" status="12 KB">
        <FileChip.Remove name="shot.png" />
      </FileChip>
    </FileChip.List>,
  );
  const remove = screen.getByRole("button", { name: "Remove shot.png" });
  // Beside it, untied: it says only the name.
  expect(remove.hasAttribute("aria-describedby")).toBe(false);
  const tip = remove.nextElementSibling as HTMLElement | null;
  expect(tip?.textContent).toBe("Remove shot.png");

  await userEvent.hover(remove);

  expect(tip?.checkVisibility()).toBe(true);
});

/*
 * The visual judge: at 390 px a long name broke mid-word (`the-export-button-on-a-phon` / `e.png`).
 * A picture's name stays on one line, its stem cut and its extension shown (the viewer's title has
 * it whole); another file's name shows whole on the phone, broken only after its separators.
 */
describe("a long name on the phone", () => {
  const LONG = "the-export-button-on-a-phone-screen-in-portrait.png";

  test("a picture's name is one line: its stem cut with an ellipsis, its extension shown", async () => {
    await atWindow(PHONE_WINDOW, async () => {
      render(
        <FileChip.List aria-label="Picked files">
          <FileChip name={LONG} kind="image" status="9 B">
            <FileChip.Remove name={LONG} />
          </FileChip>
        </FileChip.List>,
      );
      const chip = screen.getByRole("listitem");
      const extension = within(chip).getByText(".png");
      const stem = within(chip).getByText("the-export-button-on-a-phone-screen-in-portrait");
      expect(stem.scrollWidth).toBeGreaterThan(stem.clientWidth);
      expect(getComputedStyle(stem).textOverflow).toBe("ellipsis");
      // One line, and the extension inside the chip.
      expect(Math.abs(extension.getBoundingClientRect().top - stem.getBoundingClientRect().top)).toBeLessThanOrEqual(1);
      expect(extension.getBoundingClientRect().right).toBeLessThanOrEqual(chip.getBoundingClientRect().right);
    });
  });

  test("another file's name shows whole, each line ending at a separator", async () => {
    const name = "the-export-button-on-a-phone-screen-in-portrait.pdf";
    await atWindow(PHONE_WINDOW, async () => {
      render(
        <FileChip.List aria-label="Picked files">
          <FileChip name={name} kind="file" status="9 B">
            <FileChip.Remove name={name} />
          </FileChip>
        </FileChip.List>,
      );
      const stem = within(screen.getByRole("listitem")).getByText(/^the-export/);
      expect(stem.scrollWidth).toBeLessThanOrEqual(stem.clientWidth);
      // Each line box of the text ends after a separator: no word is cut.
      const range = document.createRange();
      range.selectNodeContents(stem);
      const lines = [...range.getClientRects()].map((rect) => Math.round(rect.top));
      expect(new Set(lines).size).toBeGreaterThan(1);
      expect(getComputedStyle(stem).wordBreak).toBe("normal");
    });
  });
});

// Re-review: an extension kept whole cannot shrink, so a very long one (past 8 letters) is part
// of the stem, which is cut, and the name stays inside its chip.
test.each([
  ["a desktop", DESKTOP_WINDOW],
  ["a phone", PHONE_WINDOW],
] as const)("a name whose extension is very long stays inside its chip on %s", async (_, size) => {
  const name = `report.${"x".repeat(40)}`;
  await atWindow(size, async () => {
    render(
      <FileChip.List aria-label="Picked files">
        <FileChip name={name} kind="image" status="9 B">
          <FileChip.Remove name={name} />
        </FileChip>
      </FileChip.List>,
    );
    const chip = screen.getByRole("listitem");
    const stem = chip.querySelector<HTMLElement>("[data-part=file-stem]")!;
    expect(stem.textContent).toBe(name);
    expect(stem.getBoundingClientRect().right).toBeLessThanOrEqual(chip.getBoundingClientRect().right);
  });
});
