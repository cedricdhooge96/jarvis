import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test, vi } from "vitest";
import "../index.css";
import inboxRequestJson from "../../../fixtures/samples/inbox-request.json";
import type { Attachment } from "../protocol/generated/Attachment";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import { Attachments } from "./Attachments";
import { mountApp, SAMPLES, seeded, seedWith, unmountAll, type Mounted } from "./test-support";

afterEach(unmountAll);

const ID = "acme-demo-101-3";
const SHOT: Attachment = { id: "a".repeat(32), name: "shot.png", contentType: "image/png", sizeBytes: 2048 };
const SPEC: Attachment = { id: "b".repeat(32), name: "spec.pdf", contentType: "application/pdf", sizeBytes: 1_572_864 };
const ICON: Attachment = { id: "d".repeat(32), name: "icon.svg", contentType: "image/svg+xml", sizeBytes: 300 };

/** The text Question 101-3, answered with `attachments`. */
function answeredWith(attachments: Attachment[]) {
  return seedWith({
    questions: { [ID]: SAMPLES.text },
    inbox: [{ ...SAMPLES.answer, id: "1793352900000-answer-files", question: ID, answer: "runs.csv", attachments } as InboxEntry],
  });
}

/** Stores bytes under each attachment's id, as an earlier upload did. */
async function seedAssets(app: Mounted, attachments: Attachment[]) {
  for (const { id, name } of attachments) {
    await app.transport.putAsset({ id, name, contentType: "" }, new Uint8Array([1, 2, 3]), `seed-${id}`);
  }
}

/** Opens the answered Question's row to its read-only card. */
async function openRow(): Promise<HTMLElement> {
  fireEvent.click(await screen.findByRole("button", { name: /^Answered/ }));
  return screen.findByTestId(`question-${ID}`);
}

describe("attachments", () => {
  test("shows the stored attachments of an answer as an image and a link", async () => {
    const app = mountApp({ fixture: answeredWith([SHOT, SPEC]) });
    await seedAssets(app, [SHOT, SPEC]);
    const card = await openRow();

    const list = within(card).getByRole("list", { name: "Attachments" });
    // The thumbnail opens the viewer once its bytes arrived (Task 5), and its Save is the download its link was.
    const view = await within(list).findByRole("button", { name: "View shot.png" });
    const image = within(view).getByRole("img", { name: "shot.png" }) as HTMLImageElement;
    expect(image.src).toMatch(/^blob:/);
    expect(image.closest("button")?.getAttribute("aria-label")).toBe("View shot.png");
    expect(within(list).getByRole("link", { name: "Save", hidden: true }).getAttribute("href")).toBe(image.getAttribute("src"));
    const link = await within(list).findByRole("link", { name: "spec.pdf" });
    expect(link.parentElement?.textContent).toBe("spec.pdf 1.5 MB");
  });

  test("shows the attachments of a selected request", async () => {
    const notes: Attachment = { id: "c".repeat(32), name: "notes.md", contentType: "text/markdown", sizeBytes: 900 };
    const request = { ...(inboxRequestJson as object), id: "1-request", attachments: [notes] } as InboxEntry;
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-101": SAMPLES.item }, inbox: [request] }) });
    await seedAssets(app, [notes]);

    fireEvent.click(await screen.findByTestId("hex-request-1-request"));
    const panel = await screen.findByRole("region", { name: "Request" });

    const list = within(panel).getByRole("list", { name: "Attachments" });
    await within(list).findByRole("link", { name: "notes.md" });
    expect(within(list).getByRole("listitem").textContent).toBe("notes.md 900 B");
    // Under the request's text.
    expect(list.previousElementSibling?.textContent).toBe(inboxRequestJson.text);
  });
});

describe("attachment edge cases", () => {
  test("shows an SVG attachment as an image without a link", async () => {
    const app = mountApp({ fixture: answeredWith([ICON]) });
    await seedAssets(app, [ICON]);
    const card = await openRow();

    const item = within(within(card).getByRole("list", { name: "Attachments" })).getByRole("listitem");
    await waitFor(() => expect((within(item).getByRole("img") as HTMLImageElement).src).toMatch(/^blob:/));
    expect([...item.children].map((child) => child.localName)).toEqual(["img"]);
    expect(within(item).getByRole("img", { name: "icon.svg" })).toBeTruthy();
  });
});

/** Records the blob URLs made (with each blob's type) and revoked while `run` runs. */
async function watchingBlobUrls(run: (made: { url: string; type: string }[], revoked: string[]) => Promise<void>) {
  const made: { url: string; type: string }[] = [];
  const revoked: string[] = [];
  const create = URL.createObjectURL.bind(URL);
  const revoke = URL.revokeObjectURL.bind(URL);
  URL.createObjectURL = (blob: Blob) => {
    const url = create(blob);
    made.push({ url, type: blob.type });
    return url;
  };
  URL.revokeObjectURL = (url: string) => {
    revoked.push(url);
    revoke(url);
  };
  try {
    await run(made, revoked);
  } finally {
    URL.createObjectURL = create;
    URL.revokeObjectURL = revoke;
  }
}

const bytes = () => Promise.resolve(new Blob([new Uint8Array([1])]));

describe("Attachments", () => {
  test("types an image's blob with its image type and a link's as a download, and revokes its URLs on unmount", async () => {
    await watchingBlobUrls(async (made, revoked) => {
      const view = render(<Attachments items={[SHOT, SPEC]} getAsset={bytes} />);
      await waitFor(() => expect(made).toHaveLength(2));
      expect(made.map(({ type }) => type).toSorted()).toEqual(["application/octet-stream", "image/png"]);

      view.unmount();
      expect(revoked.toSorted()).toEqual(made.map(({ url }) => url).toSorted());
    });
  });

  test("revokes the old blob URLs when the attachments change", async () => {
    await watchingBlobUrls(async (made, revoked) => {
      const view = render(<Attachments items={[SHOT]} getAsset={bytes} />);
      await waitFor(() => expect(made).toHaveLength(1));
      const first = made[0]!.url;

      view.rerender(<Attachments items={[SPEC]} getAsset={bytes} />);
      await waitFor(() => expect(made).toHaveLength(2));

      expect(revoked).toEqual([first]);
      expect(screen.getByRole("link", { name: "spec.pdf" }).getAttribute("href")).toBe(made[1]!.url);
    });
  });

  test("says a file is unavailable when its bytes cannot be read", async () => {
    const logged = vi.spyOn(console, "error").mockImplementation(() => undefined);
    render(<Attachments items={[SHOT, SPEC]} getAsset={() => Promise.reject(new Error("not_found: no asset"))} />);

    const items = await screen.findAllByText("unavailable");
    expect(items.map((status) => status.parentElement?.textContent)).toEqual(["shot.png unavailable", "spec.pdf unavailable"]);
    expect(screen.queryByRole("img")).toBeNull();
    expect(screen.queryByRole("link")).toBeNull();
    // Logged, so a missing asset can be found.
    expect(logged.mock.calls.map(([message]) => message)).toEqual([`attachment ${SHOT.id} is unavailable:`, `attachment ${SPEC.id} is unavailable:`]);
  });

  test("shows an SVG typed with parameters or capitals as an image without a link", async () => {
    render(<Attachments items={[{ ...ICON, contentType: "Image/SVG+XML; charset=utf-8" }]} getAsset={bytes} />);

    const item = screen.getByRole("listitem");
    await waitFor(() => expect((within(item).getByRole("img", { name: "icon.svg" }) as HTMLImageElement).src).toMatch(/^blob:/));
    expect([...item.children].map((child) => child.localName)).toEqual(["img"]);
  });

  test("a sent image's thumbnail opens the viewer on its blob URL, with Save, and gives the focus back", async () => {
    const canvas = new OffscreenCanvas(30, 20);
    canvas.getContext("2d")!.fillRect(0, 0, 30, 20);
    const picture = await canvas.convertToBlob({ type: "image/png" });
    render(<Attachments items={[SHOT]} getAsset={() => Promise.resolve(picture)} />);
    const view = await screen.findByRole("button", { name: "View shot.png" });
    const thumb = within(view).getByRole("img", { name: "shot.png" }) as HTMLImageElement;
    await waitFor(() => expect(thumb.src).toMatch(/^blob:/));
    expect(thumb.getBoundingClientRect().width).toBe(70);

    await userEvent.click(view);

    const dialog = screen.getByRole("dialog", { name: "shot.png" });
    expect((within(dialog).getByRole("img", { name: "shot.png" }) as HTMLImageElement).src).toBe(thumb.src);
    expect(within(dialog).getByRole("link", { name: "Save" }).getAttribute("download")).toBe("shot.png");
    await userEvent.keyboard("{Escape}");
    expect(document.activeElement).toBe(view);
  });

  test("a sent image whose bytes are not an image: its thumbnail is an icon and the viewer refuses", async () => {
    render(<Attachments items={[SHOT]} getAsset={bytes} />);
    const view = await screen.findByRole("button", { name: "View shot.png" });
    await waitFor(() => expect(within(view).queryByRole("img")).toBeNull());

    await userEvent.click(view);

    expect(within(screen.getByRole("dialog", { name: "shot.png" })).getByRole("alert").textContent).toMatch(/^shot\.png cannot be shown/);
  });

  test("a sent image opens nothing until its bytes arrive, and a read that fails leaves it unavailable with no viewer", async () => {
    let fail: (error: Error) => void = () => undefined;
    const pending = new Promise<Blob>((_, reject) => {
      fail = reject;
    });
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    render(<Attachments items={[SHOT]} getAsset={() => pending} />);

    // On its way (a remote tab's reads are queued): the thumbnail's box alone, no control.
    expect(screen.getByRole("img", { name: "shot.png" })).toBeTruthy();
    expect(screen.queryByRole("button")).toBeNull();

    fail(new Error("socket closed"));

    expect((await screen.findByText("unavailable")).parentElement?.textContent).toBe("shot.png unavailable");
    expect(screen.queryByRole("button")).toBeNull();
    expect(document.querySelector("dialog")).toBeNull();
  });

  test("renders nothing without attachments", () => {
    const view = render(<Attachments items={[]} getAsset={() => Promise.reject(new Error("unused"))} />);
    expect(view.container.innerHTML).toBe("");
    expect(screen.queryByRole("list")).toBeNull();
  });
});
