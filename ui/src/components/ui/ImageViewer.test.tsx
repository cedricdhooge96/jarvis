import { render, screen, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { ImageViewer } from "./ImageViewer";

afterEach(unmountAll);

/** A blob URL of a real PNG of `width` by `height`, drawn on a canvas. */
async function png(width: number, height: number): Promise<string> {
  const canvas = new OffscreenCanvas(width, height);
  const context = canvas.getContext("2d")!;
  context.fillStyle = "teal";
  context.fillRect(0, 0, width, height);
  return URL.createObjectURL(await canvas.convertToBlob({ type: "image/png" }));
}

/** A blob URL of bytes no browser decodes as an image: a PNG's signature and nothing after it. */
const broken = () => URL.createObjectURL(new Blob([new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])], { type: "image/png" }));

const thumbnail = (name = "shot.png") => screen.getByRole("button", { name: `View ${name}` });
const viewer = () => document.querySelector<HTMLDialogElement>("[data-part=image-viewer]")!;

/** Waits until `image` decoded, or failed to. */
async function settled(image: HTMLImageElement) {
  await expect.poll(() => image.complete).toBe(true);
}

describe("ImageViewer", () => {
  test("its thumbnail opens the image in a dialog named by the file, with Save, and Escape gives the focus back", async () => {
    const src = await png(320, 200);
    render(<ImageViewer src={src} name="shot.png" size="tile" />);

    const trigger = thumbnail();
    expect([trigger.getAttribute("type"), trigger.getAttribute("aria-haspopup")]).toEqual(["button", "dialog"]);
    expect((within(trigger).getByRole("img", { name: "shot.png" }) as HTMLImageElement).getAttribute("src")).toBe(src);
    expect(viewer().open).toBe(false);

    await userEvent.click(trigger);

    expect(viewer().open).toBe(true);
    const dialog = screen.getByRole("dialog", { name: "shot.png" });
    const shown = within(dialog).getByRole("img", { name: "shot.png" }) as HTMLImageElement;
    await settled(shown);
    // At its natural size while it fits.
    expect([shown.naturalWidth, shown.getBoundingClientRect().width, shown.getBoundingClientRect().height]).toEqual([320, 320, 200]);
    const save = within(dialog).getByRole("link", { name: "Save" });
    expect([save.getAttribute("href"), save.getAttribute("download")]).toEqual([src, "shot.png"]);
    expect(within(dialog).queryByRole("alert")).toBeNull();

    await userEvent.keyboard("{Escape}");

    expect(viewer().open).toBe(false);
    expect(document.activeElement).toBe(trigger);
  });

  test("its Close closes it and a close the browser makes (the phone's Back) closes it too, each giving the focus back", async () => {
    render(<ImageViewer src={await png(10, 10)} name="shot.png" size="tile" />);

    await userEvent.click(thumbnail());
    await userEvent.click(within(viewer()).getByRole("button", { name: "Close" }));
    expect(viewer().open).toBe(false);
    expect(document.activeElement).toBe(thumbnail());

    await userEvent.click(thumbnail());
    // A back gesture: the close request's `cancel`, then the browser's close.
    viewer().dispatchEvent(new Event("cancel", { cancelable: true }));
    viewer().close();
    await expect.poll(() => document.activeElement).toBe(thumbnail());
    expect(viewer().open).toBe(false);

    // It opens again after a close the browser made.
    await userEvent.click(thumbnail());
    expect(viewer().open).toBe(true);
  });

  test("a huge image is fitted inside the window, at a desktop's size and a phone's", async () => {
    render(<ImageViewer src={await png(4000, 3000)} name="huge.png" size="tile" />);
    await userEvent.click(thumbnail("huge.png"));
    const shown = within(viewer()).getByRole("img", { name: "huge.png" }) as HTMLImageElement;
    await settled(shown);

    const fits = () => {
      const box = shown.getBoundingClientRect();
      expect(box.width).toBeGreaterThan(100);
      expect([box.left >= 0, box.top >= 0, box.right <= window.innerWidth, box.bottom <= window.innerHeight]).toEqual([true, true, true, true]);
      // Not stretched: the picture keeps its 4 by 3 shape.
      expect(Math.abs(box.width / box.height - 4 / 3)).toBeLessThan(0.02);
      // Nothing scrolls: the whole image shows at once.
      const main = viewer().querySelector("main")!;
      expect(main.scrollHeight).toBeLessThanOrEqual(main.clientHeight);
      expect(main.scrollWidth).toBeLessThanOrEqual(main.clientWidth);
    };
    await atWindow(DESKTOP_WINDOW, fits);
    await atWindow(PHONE_WINDOW, fits);
  });

  test("between the phone and the wide breakpoint (a small desktop window, a tablet) the viewer spans the window, a landscape image fitted to it", async () => {
    render(<ImageViewer src={await png(1600, 900)} name="wide.png" size="tile" />);
    await userEvent.click(thumbnail("wide.png"));
    const shown = within(viewer()).getByRole("img", { name: "wide.png" }) as HTMLImageElement;
    await settled(shown);

    await atWindow([1000, 800], () => {
      const dialog = viewer().getBoundingClientRect();
      expect([dialog.left, dialog.width, dialog.top, dialog.height]).toEqual([0, 1000, 0, 800]);
      const main = viewer().querySelector("main")!;
      const room = main.clientWidth - 2 * Number.parseFloat(getComputedStyle(main).paddingLeft);
      const box = shown.getBoundingClientRect();
      // As wide as the main allows (the 1600px image is wider), its 16 by 9 shape kept.
      expect(Math.abs(box.width - room)).toBeLessThan(1);
      expect(Math.abs(box.width / box.height - 16 / 9)).toBeLessThan(0.02);
    });
  });

  test("bytes that are not an image: the thumbnail shows a picture icon, and the viewer refuses with why and keeps Save", async () => {
    const src = broken();
    render(<ImageViewer src={src} name="shot.png" size="tile" />);
    // The thumbnail's image fails to decode and gives way to the icon.
    await expect.poll(() => within(thumbnail()).queryByRole("img")).toBeNull();
    expect(thumbnail().querySelector("svg")?.getAttribute("aria-hidden")).toBe("true");

    await userEvent.click(thumbnail());

    const dialog = screen.getByRole("dialog", { name: "shot.png" });
    expect(within(dialog).queryByRole("img")).toBeNull();
    expect(within(dialog).getByRole("alert").textContent).toBe("shot.png cannot be shown: its bytes are not an image this window can read.");
    expect(within(dialog).getByRole("link", { name: "Save" }).getAttribute("href")).toBe(src);
  });

  test("a thumbnail is 72px as a tile and 44px in a chip: a touch target either way", async () => {
    const src = await png(200, 100);
    render(
      <>
        <ImageViewer src={src} name="tile.png" size="tile" />
        <ImageViewer src={src} name="chip.png" size="chip" />
      </>,
    );
    const sizes = () => [thumbnail("tile.png"), thumbnail("chip.png")].map((button) => [button.getBoundingClientRect().width, button.getBoundingClientRect().height]);
    await atWindow(DESKTOP_WINDOW, () => expect(sizes()).toEqual([[72, 72], [44, 44]]));
    await atWindow(PHONE_WINDOW, () => expect(sizes()).toEqual([[72, 72], [44, 44]]));
  });

  test("its thumbnail inside a form sends nothing", async () => {
    let submitted = 0;
    render(
      <form
        onSubmit={(event) => {
          event.preventDefault();
          submitted += 1;
        }}
      >
        <ImageViewer src={await png(10, 10)} name="shot.png" size="chip" />
      </form>,
    );

    await userEvent.click(thumbnail());
    await userEvent.click(within(viewer()).getByRole("button", { name: "Close" }));

    expect(submitted).toBe(0);
  });
});

describe("ImageViewer.Still", () => {
  test("an SVG's thumbnail is a picture alone: no control opens it, and a script inside it never runs", async () => {
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" onload="window.stillRan = true"><script>window.stillRan = true</script><rect width="10" height="10"/></svg>`;
    const src = URL.createObjectURL(new Blob([svg], { type: "image/svg+xml" }));
    const view = render(<ImageViewer.Still src={src} name="icon.svg" size="tile" />);

    const image = screen.getByRole("img", { name: "icon.svg" }) as HTMLImageElement;
    await settled(image);
    expect(image.naturalWidth).toBe(10);
    expect(view.container.querySelector("button, a, dialog")).toBeNull();
    expect(image.getBoundingClientRect().width).toBe(72);
    expect((window as { stillRan?: boolean }).stillRan).toBeUndefined();
  });
});

test("a thumbnail, a picture with no words, shows its name as a tooltip under a hovering mouse (spec item 11)", async () => {
  render(<ImageViewer src="data:image/gif;base64,R0lGODlhAQABAAAAACw=" name="shot.png" size="tile" />);
  const opener = screen.getByRole("button", { name: "View shot.png" });
  // Beside it, untied: it says only the name.
  expect(opener.hasAttribute("aria-describedby")).toBe(false);
  const tip = opener.nextElementSibling as HTMLElement | null;
  expect(tip?.textContent).toBe("View shot.png");

  await userEvent.hover(opener);

  expect(tip?.checkVisibility()).toBe(true);
});

// The visual judge: Save was a small underlined link in the viewer's foot. It is the viewer's one
// action: an outlined button's look, 44px tall at least on a phone and on a desktop.
test.each([
  ["a phone", PHONE_WINDOW],
  ["a desktop", DESKTOP_WINDOW],
] as const)("the viewer's Save is a button-sized target on %s", async (_, size) => {
  await atWindow(size, async () => {
    render(<ImageViewer src={await png(10, 10)} name="shot.png" size="tile" />);
    await userEvent.click(thumbnail());
    const save = within(screen.getByRole("dialog", { name: "shot.png" })).getByRole("link", { name: "Save" });
    const box = save.getBoundingClientRect();
    expect(box.height).toBeGreaterThanOrEqual(44);
    expect(box.width).toBeGreaterThanOrEqual(44);
    expect(getComputedStyle(save).textDecorationLine).toBe("none");
  });
});
