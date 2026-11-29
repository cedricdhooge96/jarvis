import { act, fireEvent, renderHook, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import { useClosedQuestionsLetGo, usePendingFiles } from "./useAttach";
import { dragFiles, mountApp, OTHER_ITEM, pasteFiles, pasteNothing, SAMPLES, seeded, seedWith, unmountAll } from "../components/test-support";

afterEach(unmountAll);

const SEED = seeded({ items: { "acme-demo-101": SAMPLES.item }, questions: { "acme-demo-101-1": SAMPLES.choice } });
const shot = () => new File(["png-bytes"], "shot.png", { type: "image/png" });
const part = <E extends HTMLElement>(name: string) => document.querySelector<E>(`[data-part=${name}]`);
const addField = () => document.querySelector('[data-attach-scope="add"]')!;

/** Opens Add work from the hive's + ADD, on Describe: the tab with the paperclip (board 4.1). */
async function openAdd() {
  await userEvent.click(await screen.findByTestId("hex-add"));
  await waitFor(() => expect(part<HTMLDialogElement>("add-dialog")?.open).toBe(true));
  await userEvent.click(screen.getByRole("tab", { name: "Describe" }));
}

describe("attachment edge cases", () => {
  test("lets dragged text drop into the field", async () => {
    mountApp({ fixture: SEED });
    await openAdd();

    // A dispatch answers false when the page prevented the default: here it must not.
    expect(dragFiles("dragover", addField(), [])).toBe(true);
    expect(dragFiles("drop", addField(), [])).toBe(true);
  });

  test("takes dropped files", async () => {
    mountApp({ fixture: SEED });
    await openAdd();

    expect(dragFiles("dragover", addField(), [shot()])).toBe(false);
    expect(dragFiles("drop", addField(), [shot()])).toBe(false);

    expect(part("add-chips")?.textContent).toMatch(/shot\.png/);
  });
});

describe("a pasted picture the webview leaves out of the event (WebKitGTK)", () => {
  const screenshot = () => new File([new Uint8Array([0x89, 0x50, 0x4e, 0x47])], "image.png", { type: "image/png" });

  test("a paste that carries nothing asks the shell, and its picture becomes a chip", async () => {
    const app = mountApp({ fixture: SEED });
    app.shellFake.clipboard.image = screenshot();
    await openAdd();

    pasteNothing(addField());

    await waitFor(() => expect(within(part("add-chips")!).getByRole("button", { name: "Remove image.png" })).toBeTruthy());
    expect(app.shellFake.calls.clipboardImage).toBe(1);
  });

  test("a text paste never asks the shell", async () => {
    const app = mountApp({ fixture: SEED });
    await openAdd();

    expect(pasteFiles(addField(), [])).toBe(true);

    expect(app.shellFake.calls.clipboardImage).toBe(0);
  });

  test("a file paste never asks the shell: the event's file is taken", async () => {
    const app = mountApp({ fixture: SEED });
    await openAdd();

    expect(pasteFiles(addField(), [shot()])).toBe(false);

    expect(app.shellFake.calls.clipboardImage).toBe(0);
    expect(part("add-chips")?.textContent).toMatch(/shot\.png/);
  });

  test("a remote tab has no shell to ask", async () => {
    const app = mountApp({ fixture: SEED, role: "remote" });
    app.shellFake.clipboard.image = screenshot();
    await openAdd();

    pasteNothing(addField());
    await act(() => Promise.resolve());

    expect(app.shellFake.calls.clipboardImage).toBe(0);
    expect(part("add-chips")).toBeNull();
  });

  test("with no picture on the clipboard nothing happens, and the error line stays as it was", async () => {
    const app = mountApp({ fixture: SEED });
    await openAdd();
    pasteFiles(addField(), [new File(["zip"], "tool.zip")]);
    const refused = part("add-error")?.textContent;

    pasteNothing(addField());
    await waitFor(() => expect(app.shellFake.calls.clipboardImage).toBe(1));
    await act(() => Promise.resolve());

    expect(part("add-chips")).toBeNull();
    expect(part("add-error")?.textContent).toBe(refused);
  });

  test("a clipboard the shell cannot read shows the scope's error line", async () => {
    const app = mountApp({ fixture: SEED });
    app.shellFake.clipboard.image = new Error("the clipboard could not be read");
    await openAdd();

    pasteNothing(addField());

    await waitFor(() => expect(part("add-error")?.textContent).toBe("Attachment not added: the clipboard could not be read"));
  });
});

describe("a file dropped outside a field", () => {
  test("a file dropped on the hive does not reach the webview's default action", async () => {
    mountApp({ fixture: SEED });
    const hive = await screen.findByTestId("hex-acme-demo-101");

    // With Tauri's own drop handler off, an unprevented drop would open the file in the window.
    expect(dragFiles("dragover", hive, [shot()])).toBe(false);
    expect(dragFiles("drop", hive, [shot()])).toBe(false);
    expect(document.querySelector("[data-action=remove-file]")).toBeNull();
    // Dragged text keeps its default everywhere.
    expect(dragFiles("dragover", hive, [])).toBe(true);
    expect(dragFiles("drop", hive, [])).toBe(true);
  });

  test("a file dropped in a field still attaches", async () => {
    mountApp({ fixture: SEED });
    const card = await screen.findByTestId("question-acme-demo-101-1");
    const field = card.querySelector('[data-attach-scope="question:acme-demo-101-1"]')!;

    expect(dragFiles("dragover", field, [shot()])).toBe(false);
    expect(dragFiles("drop", field, [shot()])).toBe(false);

    expect(within(card).getByRole("button", { name: "Remove shot.png" })).toBeTruthy();
  });
});

describe("pending files live above the cards and the dialog", () => {
  test("a card's files survive the card leaving the column and coming back", async () => {
    mountApp({ fixture: seedWith({ items: { "acme-demo-102": OTHER_ITEM } }) });
    const card = await screen.findByTestId("question-acme-demo-101-1");
    pasteFiles(within(card).getByRole("textbox", { name: "Free answer" }), [shot()]);

    // The phone may fold the hive away, so the cells are pressed directly.
    fireEvent.click(screen.getByTestId("hex-acme-demo-102"));
    expect(screen.queryByTestId("question-acme-demo-101-1")).toBeNull();
    fireEvent.click(screen.getByTestId("hex-acme-demo-101"));

    const back = screen.getByTestId("question-acme-demo-101-1");
    expect(within(back).getByRole("button", { name: "Remove shot.png" })).toBeTruthy();
    expect(document.getElementById("attach-acme-demo-101-1")?.getAttribute("aria-label")).toBe("Attach files, 1 chosen");
  });

  test("a request's files survive the dialog closing and opening again", async () => {
    mountApp({ fixture: SEED });
    await openAdd();
    dragFiles("drop", addField(), [shot()]);

    await userEvent.keyboard("{Escape}");
    expect(part<HTMLDialogElement>("add-dialog")?.open).toBe(false);
    await openAdd();

    expect(within(part("add-chips")!).getByRole("button", { name: "Remove shot.png" })).toBeTruthy();
    expect(part("add-attach")?.getAttribute("aria-label")).toBe("Attach files, 1 chosen");
  });

  test("counts from the latest pick, so two picks in one tick keep the eight-file cap", async () => {
    mountApp({ fixture: SEED });
    await openAdd();
    const five = (from: number) => Array.from({ length: 5 }, (_, index) => new File(["png"], `shot-${from + index}.png`, { type: "image/png" }));

    // A paste and a drop before React renders again: the second must see the first's files.
    act(() => {
      pasteFiles(addField(), five(1));
      dragFiles("drop", addField(), five(6));
    });

    expect(part("add-chips")?.querySelectorAll("li")).toHaveLength(8);
    expect(part("add-error")?.textContent).toBe("Attachment not added: shot-9.png: at most 8 files; shot-10.png: at most 8 files");
  });

  test("numbers the picked files once across the page", async () => {
    mountApp({ fixture: SEED });
    const card = await screen.findByTestId("question-acme-demo-101-1");
    pasteFiles(within(card).getByRole("textbox", { name: "Free answer" }), [shot()]);
    await openAdd();
    dragFiles("drop", addField(), [shot(), shot()]);

    const keys = [...part("add-chips")!.querySelectorAll<HTMLElement>("[data-action=remove-file]")].map((remove) => remove.dataset.key);
    expect(keys).toEqual(["2", "3"]);
  });
});

describe("the clipboard's picture, answered late", () => {
  const scope = "add";
  const picture = () => new File([new Uint8Array([0x89, 0x50, 0x4e, 0x47])], "image.png", { type: "image/png" });

  /** A promise and the calls that settle it, for an answer that comes when the test says. */
  function deferred<T>() {
    let resolve!: (value: T) => void;
    const promise = new Promise<T>((settle) => {
      resolve = settle;
    });
    return { promise, resolve };
  }

  /** The page's picked files over a shell whose reads wait for `answer`, and an asset store whose uploads wait for `stored`. */
  function pendingWith() {
    const reads: ReturnType<typeof deferred<File | null>>[] = [];
    const stored = deferred<void>();
    const clipboard = {
      clipboardImage: () => {
        const read = deferred<File | null>();
        reads.push(read);
        return read.promise;
      },
    };
    const assets = {
      put: async (meta: { id: string; contentType: string }, bytes: Uint8Array) => {
        await stored.promise;
        return { id: meta.id, name: "stored", contentType: meta.contentType, sizeBytes: bytes.length };
      },
      remove: () => Promise.resolve(),
      get: () => Promise.reject(new Error("unused")),
    };
    const { result } = renderHook(() => usePendingFiles(assets, () => {}, clipboard));
    return { result, reads, stored };
  }

  test("an answer that comes after Send began is dropped: it would land in an upload that has started", async () => {
    const { result, reads, stored } = pendingWith();
    act(() => result.current.add(scope, [shot()]));
    let asked!: Promise<void>;
    act(() => {
      asked = result.current.addClipboardImage(scope);
    });
    let upload!: Promise<unknown>;
    act(() => {
      upload = result.current.upload(scope);
    });

    await act(async () => {
      reads[0]?.resolve(picture());
      await asked;
    });

    expect(result.current.of(scope).pending.map(({ name }) => name)).toEqual(["shot.png"]);
    await act(async () => {
      stored.resolve();
      await upload;
    });
  });

  test("an answer that comes after the scope was cleared is dropped: no stale picture in the next field", async () => {
    const { result, reads } = pendingWith();
    let asked!: Promise<void>;
    act(() => {
      asked = result.current.addClipboardImage(scope);
    });
    act(() => result.current.clear(scope));

    await act(async () => {
      reads[0]?.resolve(picture());
      await asked;
    });

    expect(result.current.of(scope).pending).toEqual([]);
  });

  test("a held Ctrl+V asks once while its read is in flight, and again once it answered", async () => {
    const { result, reads } = pendingWith();
    let first!: Promise<void>;
    act(() => {
      first = result.current.addClipboardImage(scope);
      void result.current.addClipboardImage(scope);
      void result.current.addClipboardImage(scope);
    });
    expect(reads).toHaveLength(1);

    await act(async () => {
      reads[0]?.resolve(null);
      await first;
    });
    act(() => void result.current.addClipboardImage(scope));

    expect(reads).toHaveLength(2);
  });
});

// Review of Task 8: before the first snapshot there is no list of Questions, not an empty one.
test("with no snapshot yet, a Question's picked files are kept; a list without it lets them go", () => {
  const assets = { put: () => Promise.reject(new Error("unused")), remove: () => Promise.resolve(), get: () => Promise.reject(new Error("unused")) };
  // A Question's answer field's scope (`attachments.ts`, `question:<id>`).
  const scope = "question:acme-demo-101-1";
  const { result, rerender } = renderHook(
    ({ questions }: { questions: { id: string; status: "open" }[] | null }) => {
      const pending = usePendingFiles(assets, () => {}, null);
      useClosedQuestionsLetGo(pending, questions);
      return pending;
    },
    { initialProps: { questions: [{ id: "acme-demo-101-1", status: "open" as const }] as { id: string; status: "open" }[] | null } },
  );
  act(() => result.current.add(scope, [new File(["png"], "shot.png", { type: "image/png" })]));
  expect(result.current.of(scope).pending).toHaveLength(1);

  rerender({ questions: null });
  expect(result.current.of(scope).pending).toHaveLength(1);

  rerender({ questions: [] });
  expect(result.current.of(scope).pending).toHaveLength(0);
});
