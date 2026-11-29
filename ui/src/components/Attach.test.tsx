import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import type { Question } from "../protocol/generated/Question";
import type { Request } from "../protocol/generated/Request";
import { dragFiles, mountApp, pasteFiles, SAMPLES, seeded, seedWith, unmountAll, type Mounted } from "./test-support";

afterEach(unmountAll);

const ID = "acme-demo-101-3";
const SCOPE = `question:${ID}`;
const TEXT_QUESTION = seedWith({ questions: { [ID]: SAMPLES.text } });
/** The base store: item 101 with its open choice question. */
const SEED = seeded({ items: { "acme-demo-101": SAMPLES.item }, questions: { "acme-demo-101-1": SAMPLES.choice } });

const shot = () => new File(["png-bytes"], "shot.png", { type: "image/png" });
const spec = () => new File(["%PDF"], "spec.pdf");
const HELP = "Images, PDF, text, Markdown, CSV or JSON; up to 20 MiB each (SVG 2 MiB), 8 files at most.";

const card = () => screen.getByTestId(`question-${ID}`);
const formOf = () => card().querySelector<HTMLFormElement>("form[data-action=answer-text]")!;
const answerField = () => within(card()).getByRole("textbox", { name: "Free answer" }) as HTMLInputElement;
const clip = () => document.getElementById(`attach-${ID}`) as HTMLButtonElement;
const send = () => within(formOf()).getByRole("button", { name: "Send" }) as HTMLButtonElement;
const banner = () => screen.queryByTestId("banner");
const part = <E extends HTMLElement>(name: string) => document.querySelector<E>(`[data-part=${name}]`);

const paste = pasteFiles;

/** The elements a field's box renders, by tag: hidden ones (the file input) left out. */
function renderedTags(element: Element): string[] {
  return [...element.children].filter((child) => child.checkVisibility()).map((child) => child.localName);
}

function inboxAdds(app: Mounted, kind: string) {
  return app.transport.sent.flatMap((request: Request) => (request.type === "inbox.add" && request.doc.kind === kind ? [request.doc] : []));
}

/** Opens Add work from the hive's + ADD, on Describe: the tab with the paperclip (board 4.1). */
async function openAdd() {
  await userEvent.click(await screen.findByTestId("hex-add"));
  await waitFor(() => expect(part<HTMLDialogElement>("add-dialog")?.open).toBe(true));
  await userEvent.click(screen.getByRole("tab", { name: "Describe" }));
}

const requestText = () => screen.getByRole("textbox", { name: "Describe the work" }) as HTMLTextAreaElement;

describe("attachments", () => {
  test("puts the paperclip inside the answer field, after the input and before Send, with no row of its own", async () => {
    mountApp({ fixture: TEXT_QUESTION });
    await screen.findByTestId(`question-${ID}`);

    const field = formOf().querySelector(`[data-attach-scope="${SCOPE}"]`)!;
    expect(renderedTags(field)).toEqual(["label", "input", "button"]);
    expect(field.contains(answerField())).toBe(true);
    expect(clip().parentElement).toBe(field);
    expect([clip().type, clip().dataset.action, clip().dataset.scope]).toEqual(["button", "pick-files", SCOPE]);
    expect(clip().getAttribute("aria-label")).toBe("Attach files");
    // The help alone: its tooltip says only its name (spec item 11), so it is no description.
    expect(document.getElementById(clip().getAttribute("aria-describedby")!)?.textContent).toBe(HELP);
    expect(clip().nextElementSibling?.textContent).toBe("Attach files");
    expect(clip().querySelector("svg")?.getAttribute("aria-hidden")).toBe("true");
    // The field and Send share the answer row; nothing else sits in the form.
    expect(field.nextElementSibling).toBe(send());
    expect(renderedTags(formOf())).toEqual(["div"]);
    expect(formOf().querySelector("ul, [role=alert]")).toBeNull();
  });

  test("shows chosen files as chips under the field, each with a named remove button, and counts them on the clip", async () => {
    mountApp({ fixture: TEXT_QUESTION });
    await screen.findByTestId(`question-${ID}`);

    expect(paste(answerField(), [shot(), spec()])).toBe(false);

    expect(clip().getAttribute("aria-label")).toBe("Attach files, 2 chosen");
    const count = clip().querySelector("span")!;
    expect([count.textContent, count.getAttribute("aria-hidden")]).toEqual(["2", "true"]);
    const chips = within(formOf()).getByRole("list", { name: "Files to send" });
    expect(chips.previousElementSibling).toBe(send().parentElement);
    const [first] = within(chips).getAllByRole("listitem");
    // The chip's own spans: its thumbnail's button holds one once the picture fails to decode.
    const [name, size] = [...first!.querySelectorAll(":scope > span:not([role=tooltip])")] as HTMLElement[];
    expect([name?.textContent, name?.title, size?.textContent]).toEqual(["shot.png", "shot.png", "9 B"]);
    const remove = within(first!).getByRole("button", { name: "Remove shot.png" });
    expect([remove.dataset.action, remove.dataset.scope, remove.dataset.key]).toEqual(["remove-file", SCOPE, "1"]);
    expect(within(chips).getByRole("button", { name: "Remove spec.pdf" }).dataset.key).toBe("2");
  });

  test("removes a chip and gives the focus back to the paperclip", async () => {
    mountApp({ fixture: TEXT_QUESTION });
    await screen.findByTestId(`question-${ID}`);
    paste(answerField(), [shot()]);

    await userEvent.click(within(formOf()).getByRole("button", { name: "Remove shot.png" }));

    expect(within(formOf()).queryByRole("list")).toBeNull();
    expect(clip().getAttribute("aria-label")).toBe("Attach files");
    expect(document.activeElement).toBe(clip());
  });

  test("shows a refused file's reason on the card, next to the chips, and clears it on the next pick", async () => {
    mountApp({ fixture: TEXT_QUESTION });
    await screen.findByTestId(`question-${ID}`);

    paste(answerField(), [shot(), new File(["x"], "recording.mov")]);

    const alert = within(formOf()).getByRole("alert");
    expect(alert.textContent).toBe("Attachment not added: recording.mov: this type is not accepted");
    expect([alert.previousElementSibling?.localName, formOf().lastElementChild]).toEqual(["ul", alert]);
    expect(banner()?.textContent).toMatch(/Attachment not added: recording\.mov/);
    paste(answerField(), [shot()]);
    expect(within(formOf()).queryByRole("alert")).toBeNull();
    expect(banner()).toBeNull();
  });

  test("shows a failed upload on the card and lets the answer be sent again", async () => {
    const app = mountApp({ fixture: TEXT_QUESTION });
    await screen.findByTestId(`question-${ID}`);
    app.transport.failAssetsWith("quota full");
    paste(answerField(), [shot()]);

    await userEvent.click(send());

    await waitFor(() => expect(within(formOf()).getByRole("alert").textContent).toBe("Attachment not uploaded: quota full"));
    expect(inboxAdds(app, "answer")).toEqual([]);
    expect(send().disabled).toBe(false);
    expect(within(formOf()).getByRole("button", { name: "Remove shot.png" })).toBeTruthy();
  });

  test("adds a pasted file to the add dialog as a chip and counts it on the dialog's paperclip", async () => {
    mountApp({ fixture: SEED });
    await openAdd();

    expect(paste(requestText(), [shot()])).toBe(false);

    const chips = part("add-chips")!.firstElementChild as HTMLElement;
    expect([chips.localName, chips.getAttribute("aria-label")]).toEqual(["ul", "Files to send"]);
    // An image's chip leads with its thumbnail, which opens the viewer (Task 5), not the picture icon.
    expect(chips.querySelector("li")?.firstElementChild?.getAttribute("aria-label")).toBe("View shot.png");
    const remove = within(chips).getByRole("button", { name: "Remove shot.png" });
    expect([remove.dataset.action, remove.dataset.scope]).toEqual(["remove-file", "add"]);
    expect(part("add-attach")?.getAttribute("aria-label")).toBe("Attach files, 1 chosen");
    expect(part("add-attach")?.querySelector("span[aria-hidden=true]")?.textContent).toBe("1");
  });

  test("refuses a file of another type with the reason, in the dialog too", async () => {
    mountApp({ fixture: SEED });
    await openAdd();

    paste(requestText(), [new File(["x"], "tool.zip")]);

    expect(part("add-chips")?.childElementCount ?? 0).toBe(0);
    expect(banner()?.textContent).toMatch(/Attachment not added: tool\.zip: this type is not accepted/);
    expect(part("add-error")?.textContent).toBe("Attachment not added: tool.zip: this type is not accepted");
    expect(part("add-error")?.hidden).toBe(false);
  });

  test("removes a pending file", async () => {
    mountApp({ fixture: SEED });
    await openAdd();
    paste(requestText(), [shot()]);

    await userEvent.click(screen.getByRole("button", { name: "Remove shot.png" }));

    expect(part("add-chips")?.childElementCount ?? 0).toBe(0);
    expect(part("add-attach")?.getAttribute("aria-label")).toBe("Attach files");
    expect(document.activeElement).toBe(part("add-attach"));
  });

  test("uploads on Add and writes the request with the ids, never the url", async () => {
    const app = mountApp({ fixture: SEED });
    await openAdd();
    paste(requestText(), [shot()]);
    await userEvent.type(requestText(), "Look at this");

    await userEvent.click(screen.getByRole("button", { name: "Add" }));

    await waitFor(() => expect(inboxAdds(app, "request")).toHaveLength(1));
    const [written] = inboxAdds(app, "request");
    expect(app.transport.assetPuts).toHaveLength(1);
    expect(written).toMatchObject({
      attachments: [{ id: app.transport.assetPuts[0]?.id, name: "shot.png", contentType: "image/png", sizeBytes: 9 }],
    });
    expect(JSON.stringify(written)).not.toMatch(/_blob|blob:/);
    await waitFor(() => expect(part("add-chips")?.childElementCount ?? 0).toBe(0));
  });

  test("writes nothing when an upload fails", async () => {
    const app = mountApp({ fixture: SEED });
    await openAdd();
    app.transport.failAssetsWith("quota full");
    paste(requestText(), [shot()]);
    await userEvent.type(requestText(), "Look at this");

    await userEvent.click(screen.getByRole("button", { name: "Add" }));

    await waitFor(() => expect(part("add-error")?.textContent).toBe("Attachment not uploaded: quota full"));
    expect(inboxAdds(app, "request")).toEqual([]);
    expect(banner()?.textContent).toBe("Attachment not uploaded: quota full");
    // The dialog stays open with the text and the file, to try again.
    expect(part<HTMLDialogElement>("add-dialog")?.open).toBe(true);
    expect(requestText().value).toBe("Look at this");
  });

  test("uploads on Send and writes the answer with the ids", async () => {
    const app = mountApp({ fixture: TEXT_QUESTION });
    await screen.findByTestId(`question-${ID}`);
    paste(answerField(), [shot()]);
    expect(within(formOf()).getByRole("button", { name: "Remove shot.png" }).dataset.scope).toBe(SCOPE);

    await userEvent.click(send());

    await waitFor(() => expect(inboxAdds(app, "answer")).toHaveLength(1));
    const [answer] = inboxAdds(app, "answer");
    expect(answer).toMatchObject({ question: ID, answer: "runs.csv" });
    expect(answer?.kind === "answer" ? answer.attachments.map(({ id }) => id) : null).toEqual([app.transport.assetPuts[0]?.id]);
  });
});

describe("attachment edge cases", () => {
  test("asks for an answer text when only attachments wait", async () => {
    const app = mountApp({ fixture: TEXT_QUESTION });
    await screen.findByTestId(`question-${ID}`);
    const field = formOf().querySelector(`[data-attach-scope="${SCOPE}"]`)!;
    dragFiles("drop", field, [shot()]);
    await userEvent.clear(answerField());
    await userEvent.type(answerField(), "  ");

    await userEvent.click(send());

    expect(banner()?.textContent).toBe("Type an answer to send the attachments");
    expect(within(formOf()).getByRole("alert").textContent).toBe("Type an answer to send the attachments");
    expect(app.transport.assetPuts).toEqual([]);
  });

  test("disables Send while the attachments upload", async () => {
    const app = mountApp({ fixture: TEXT_QUESTION });
    await screen.findByTestId(`question-${ID}`);
    const release = app.transport.holdAssets();
    const field = formOf().querySelector(`[data-attach-scope="${SCOPE}"]`)!;
    dragFiles("drop", field, [shot()]);

    await userEvent.click(send());
    await waitFor(() => expect(send().disabled).toBe(true));

    expect(clip().disabled).toBe(true);
    const chip = within(formOf()).getByRole("listitem");
    // No control while it uploads: no Remove, and its thumbnail opens no viewer the send's clear would take away.
    expect(chip.textContent).toBe("shot.pnguploading");
    expect(within(chip).queryByRole("button")).toBeNull();
    expect(within(chip).getByRole("img", { name: "shot.png" })).toBeTruthy();
    act(() => release());
    await waitFor(() => expect(inboxAdds(app, "answer")).toHaveLength(1));
  });

  test("sends the QA card's files with its results", async () => {
    const qa = "acme-demo-101-1";
    const app = mountApp({ fixture: seedWith({ questions: { [qa]: { ...SAMPLES.qa, askedAt: SAMPLES.batch.lastWake } as Question } }) });
    const qaCard = await screen.findByTestId(`question-${qa}`);
    const results = within(qaCard).getByRole("button", { name: "Send results" });
    // The paperclip sits in the send row, before Send results, and picks through the card's own input.
    const paperclip = within(qaCard).getByRole("button", { name: "Attach files" });
    const row = results.parentElement!;
    expect([...row.children].filter((child) => child.checkVisibility())).toEqual([paperclip, results, row.lastElementChild]);
    await userEvent.upload(qaCard.querySelector<HTMLInputElement>("[data-part=file-input]")!, shot());
    expect(within(qaCard).getByRole("list", { name: "Files to send" }).previousElementSibling).toBe(results.parentElement);

    await act(async () => fireEvent.click(within(qaCard).getByRole("button", { name: "Fail" })));
    await act(async () => fireEvent.click(results));

    await waitFor(() => expect(inboxAdds(app, "answer")).toHaveLength(1));
    const [answer] = inboxAdds(app, "answer");
    expect(answer?.kind === "answer" ? answer.attachments.map(({ name }) => name) : null).toEqual(["shot.png"]);
  });
});

/** A real PNG of 40 by 30, drawn on a canvas, as a picked file. */
async function picture(name = "photo.png"): Promise<File> {
  const canvas = new OffscreenCanvas(40, 30);
  canvas.getContext("2d")!.fillRect(0, 0, 40, 30);
  return new File([await canvas.convertToBlob({ type: "image/png" })], name, { type: "image/png" });
}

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

const viewer = () => document.querySelector<HTMLDialogElement>("[data-part=image-viewer]")!;

describe("picked pictures", () => {
  test("a picked image shows its thumbnail, which opens the viewer; a picked SVG a thumbnail that opens nothing; other files their icon", async () => {
    await watchingBlobUrls(async (made) => {
      mountApp({ fixture: TEXT_QUESTION });
      await screen.findByTestId(`question-${ID}`);
      // An SVG picked with no type of its own: its blob is typed by its name, or no `<img>` would draw it.
      const svg = new File([`<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"/>`], "icon.svg");
      paste(answerField(), [await picture(), svg, spec()]);

      const [photo, icon, pdf] = within(formOf()).getAllByRole("listitem");
      const view = within(photo!).getByRole("button", { name: "View photo.png" });
      const thumb = within(view).getByRole("img", { name: "photo.png" }) as HTMLImageElement;
      expect(thumb.src).toMatch(/^blob:/);
      expect(within(icon!).getByRole("img", { name: "icon.svg" })).toBeTruthy();
      expect(within(icon!).getAllByRole("button").map((button) => button.getAttribute("aria-label"))).toEqual(["Remove icon.svg"]);
      expect(pdf!.firstElementChild?.localName).toBe("svg");
      expect(made.map(({ type }) => type)).toEqual(["image/png", "image/svg+xml"]);
      // The name, the size and Remove stay on the chip beside the thumbnail.
      expect(within(photo!).getByRole("button", { name: "Remove photo.png" })).toBeTruthy();
      expect(photo!.querySelector(":scope > span[title]")?.textContent).toBe("photo.png");

      await userEvent.click(view);
      expect(viewer().open).toBe(true);
      expect((within(screen.getByRole("dialog", { name: "photo.png" })).getByRole("img") as HTMLImageElement).src).toBe(thumb.src);
      await userEvent.keyboard("{Escape}");
      expect(viewer().open).toBe(false);
      expect(document.activeElement).toBe(view);
    });
  });

  test("a picked picture's URL is let go when its file is removed and when it is sent", async () => {
    await watchingBlobUrls(async (made, revoked) => {
      const app = mountApp({ fixture: SEED });
      await openAdd();
      paste(requestText(), [await picture("one.png"), await picture("two.png")]);
      const [one, two] = made.map(({ url }) => url);

      await userEvent.click(screen.getByRole("button", { name: "Remove one.png" }));
      expect(revoked).toEqual([one]);

      await userEvent.type(requestText(), "Look at this");
      await userEvent.click(screen.getByRole("button", { name: "Add" }));
      await waitFor(() => expect(inboxAdds(app, "request")).toHaveLength(1));
      await waitFor(() => expect(revoked).toEqual([one, two]));
    });
  });

  test("a Question that closes elsewhere lets its picked files go, their URLs with them; an open one keeps them", async () => {
    await watchingBlobUrls(async (made, revoked) => {
      const app = mountApp({ fixture: TEXT_QUESTION });
      await screen.findByTestId(`question-${ID}`);
      paste(answerField(), [await picture()]);
      expect(made).toHaveLength(1);

      // Another change: the Question still awaits its answer, so its file stays.
      await act(async () => app.transport.apply({ items: { "acme-demo-102": { ...SAMPLES.item, n: 102 } } }));
      expect(revoked).toEqual([]);
      expect(clip().getAttribute("aria-label")).toBe("Attach files, 1 chosen");

      // Answered on the phone: the engine takes it out of the open Questions.
      await act(async () => app.transport.apply({ questions: { [ID]: { __delete__: true } } }));

      await waitFor(() => expect(revoked).toEqual([made[0]?.url]));
      // Asked again under the same id, it starts with no file.
      await act(async () => app.transport.apply({ questions: { [ID]: SAMPLES.text } }));
      await screen.findByTestId(`question-${ID}`);
      expect(clip().getAttribute("aria-label")).toBe("Attach files");
    });
  });

  test("a picked picture keeps its URL and thumbnail while its upload failed, to be sent again", async () => {
    await watchingBlobUrls(async (made, revoked) => {
      const app = mountApp({ fixture: SEED });
      await openAdd();
      app.transport.failAssetsWith("quota full");
      paste(requestText(), [await picture()]);
      await userEvent.type(requestText(), "Look at this");

      await userEvent.click(screen.getByRole("button", { name: "Add" }));

      await waitFor(() => expect(part("add-error")?.textContent).toBe("Attachment not uploaded: quota full"));
      expect(revoked).toEqual([]);
      expect((screen.getByRole("img", { name: "photo.png" }) as HTMLImageElement).getAttribute("src")).toBe(made[0]?.url);
    });
  });

  test("the viewer opens over the add dialog: Escape closes only the viewer, and nothing is sent", async () => {
    const app = mountApp({ fixture: SEED });
    await openAdd();
    await userEvent.type(requestText(), "Look at this");
    paste(requestText(), [await picture()]);
    const view = screen.getByRole("button", { name: "View photo.png" });

    await userEvent.click(view);
    expect([viewer().open, part<HTMLDialogElement>("add-dialog")?.open]).toEqual([true, true]);

    await userEvent.keyboard("{Escape}");

    expect([viewer().open, part<HTMLDialogElement>("add-dialog")?.open]).toEqual([false, true]);
    expect(document.activeElement).toBe(view);
    expect(requestText().value).toBe("Look at this");
    expect(inboxAdds(app, "request")).toEqual([]);
    expect(app.transport.assetPuts).toEqual([]);

    // The next Escape is the add dialog's.
    await userEvent.keyboard("{Escape}");
    expect(part<HTMLDialogElement>("add-dialog")?.open).toBe(false);
  });
});
