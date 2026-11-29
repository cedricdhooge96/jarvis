import { render, screen } from "@testing-library/react";
import { StrictMode, useRef, useState } from "react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { Button } from "./Button";
import { ConfirmDialog } from "./ConfirmDialog";
import { Dialog } from "./Dialog";

/*
 * Escape against a dialog that may refuse it (`onCancel`). A file of its own, and the Escapes in a
 * row first: Chromium lets the page refuse a `cancel` once per user activation, and a press in an
 * earlier test of the same page would hand these tests one they must do without.
 */

afterEach(unmountAll);

const part = (name: string) => document.querySelector<HTMLElement>(`[data-part=${name}]`)!;

test("under StrictMode a dialog mounted open still answers Escape: it asks, every time", async () => {
  const said: string[] = [];
  render(
    <StrictMode>
      <Dialog open onClose={() => said.push("closed")} onCancel={() => (said.push("asked"), false)} returnFocus={{ current: null }} size="page" data-part="strict">
        <Dialog.Title>Settings</Dialog.Title>
      </Dialog>
    </StrictMode>,
  );
  const dialog = part("strict") as HTMLDialogElement;
  await userEvent.keyboard("{Escape}");
  await userEvent.keyboard("{Escape}");
  expect([dialog.open, said]).toEqual([true, ["asked", "asked"]]);
});

test("onCancel returning false holds through Escapes in a row, with no press between them (Chromium would close on a cancel it no longer lets the page refuse)", async () => {
  const said: string[] = [];
  render(
    <Dialog open onClose={() => said.push("closed")} onCancel={() => (said.push("asked"), false)} returnFocus={{ current: null }} size="page" data-part="holds">
      <Dialog.Title>Settings</Dialog.Title>
    </Dialog>,
  );
  const dialog = part("holds") as HTMLDialogElement;
  await userEvent.keyboard("{Escape}");
  await userEvent.keyboard("{Escape}");
  await userEvent.keyboard("{Escape}");
  expect([dialog.open, said]).toEqual([true, ["asked", "asked", "asked"]]);
});

/** A page whose question is mounted only while it asks, so the question mounts open. */
function AsksWithAMountedQuestion({ open }: { open: boolean }) {
  const [asking, setAsking] = useState(false);
  const [cancels, setCancels] = useState(0);
  return (
    <Dialog
      open={open}
      onClose={() => undefined}
      onCancel={() => {
        setCancels((count) => count + 1);
        setAsking(true);
        return false;
      }}
      returnFocus={{ current: null }}
      size="page"
      data-part="mounted-ask-page"
      data-cancels={cancels}
    >
      <Dialog.Title>Settings</Dialog.Title>
      {asking ? (
        <ConfirmDialog open title="Discard 1 change?" confirmLabel="Discard" onConfirm={() => setAsking(false)} onCancel={() => setAsking(false)} returnFocus={{ current: null }} data-part="mounted-ask" />
      ) : null}
    </Dialog>
  );
}

test("under StrictMode a question mounted open over the page takes the next Escape, not the page", async () => {
  const { rerender } = render(
    <StrictMode>
      <AsksWithAMountedQuestion open={false} />
    </StrictMode>,
  );
  // Opened after its mount, as Settings is: the page is on the stack, the question mounts open over it.
  rerender(
    <StrictMode>
      <AsksWithAMountedQuestion open />
    </StrictMode>,
  );
  const settings = part("mounted-ask-page") as HTMLDialogElement;
  await userEvent.keyboard("{Escape}");
  expect([settings.open, (part("mounted-ask") as HTMLDialogElement | null)?.open, settings.dataset["cancels"]]).toEqual([true, true, "1"]);
  await userEvent.keyboard("{Escape}");
  expect([settings.open, document.querySelector("[data-part=mounted-ask]"), settings.dataset["cancels"]]).toEqual([true, null, "1"]);
});

test("Escape while a field composes text (an input method) asks nothing", () => {
  const said: string[] = [];
  render(
    <Dialog open onClose={() => said.push("closed")} onCancel={() => (said.push("asked"), false)} returnFocus={{ current: null }} size="page" data-part="composing">
      <Dialog.Title>Settings</Dialog.Title>
    </Dialog>,
  );
  const event = new KeyboardEvent("keydown", { key: "Escape", isComposing: true, bubbles: true, cancelable: true });
  document.dispatchEvent(event);
  expect([said, event.defaultPrevented, (part("composing") as HTMLDialogElement).open]).toEqual([[], false, true]);
});

/** A dialog that asks before Escape closes it while it holds something, its question opened over it. */
function AsksFirst({ onClose, holds = true }: { onClose: () => void; holds?: boolean }) {
  const [open, setOpen] = useState(true);
  const [asking, setAsking] = useState(false);
  const [cancels, setCancels] = useState(0);
  const title = useRef<HTMLButtonElement>(null);
  return (
    <Dialog
      open={open}
      onClose={() => {
        onClose();
        setOpen(false);
      }}
      onCancel={() => {
        setCancels((count) => count + 1);
        if (holds) {
          setAsking(true);
          return false;
        }
        return true;
      }}
      returnFocus={{ current: null }}
      size="page"
      data-part="asks-first"
      data-cancels={cancels}
    >
      <Dialog.Head>
        <Dialog.Title>Settings</Dialog.Title>
        <Button ref={title}>Close</Button>
      </Dialog.Head>
      <Dialog.Main>
        <p>One change staged.</p>
      </Dialog.Main>
      <ConfirmDialog
        open={asking}
        title="Discard 1 change?"
        confirmLabel="Discard"
        onConfirm={() => setOpen(false)}
        onCancel={() => setAsking(false)}
        returnFocus={title}
        data-part="discard-ask"
      />
    </Dialog>
  );
}

test("onCancel returning false keeps the dialog open on Escape; a second Escape closes the question opened over it, not the dialog under it", async () => {
  let closes = 0;
  render(<AsksFirst onClose={() => (closes += 1)} />);
  const settings = part("asks-first") as HTMLDialogElement;
  const ask = part("discard-ask") as HTMLDialogElement;
  expect(settings.open).toBe(true);

  await userEvent.keyboard("{Escape}");
  expect([settings.open, ask.open, settings.dataset["cancels"], closes]).toEqual([true, true, "1", 0]);
  expect(ask.contains(document.activeElement)).toBe(true);

  // Keep editing: Escape reaches the question on top, and the dialog under it hears nothing.
  await userEvent.keyboard("{Escape}");
  expect([settings.open, ask.open, settings.dataset["cancels"], closes]).toEqual([true, false, "1", 0]);

  // Escape again asks again, and so on, with no press between (no user activation).
  await userEvent.keyboard("{Escape}");
  expect([settings.open, ask.open, settings.dataset["cancels"]]).toEqual([true, true, "2"]);
  await userEvent.keyboard("{Escape}");
  expect([settings.open, ask.open, settings.dataset["cancels"], closes]).toEqual([true, false, "2", 0]);
  await userEvent.keyboard("{Escape}");
  expect([settings.open, ask.open, settings.dataset["cancels"]]).toEqual([true, true, "3"]);
  await userEvent.click(screen.getByRole("button", { name: "Discard" }));
  expect(settings.open).toBe(false);
  expect(closes).toBe(0);
});

test("a held Escape's repeats ask nothing: the question it opened stays, and once the question closes the page under it hears none", async () => {
  let closes = 0;
  render(<AsksFirst onClose={() => (closes += 1)} />);
  const settings = part("asks-first") as HTMLDialogElement;
  const ask = part("discard-ask") as HTMLDialogElement;
  /** The key's auto-repeat while it is held: a keydown with `repeat` set, on what holds the focus. */
  const repeat = () => {
    const event = new KeyboardEvent("keydown", { key: "Escape", repeat: true, bubbles: true, cancelable: true });
    (document.activeElement ?? document.body).dispatchEvent(event);
    return event.defaultPrevented;
  };

  await userEvent.keyboard("{Escape}");
  const overTheQuestion = repeat();
  // Its default prevented all the same: a held key's repeat would else make the browser's own close request (a `cancel`).
  expect([settings.open, ask.open, settings.dataset["cancels"], overTheQuestion]).toEqual([true, true, "1", true]);

  await userEvent.keyboard("{Escape}");
  const overThePage = repeat();
  expect([settings.open, ask.open, settings.dataset["cancels"], closes, overThePage]).toEqual([true, false, "1", 0, true]);
});

test("onCancel returning true lets Escape close the dialog, reported through onClose", async () => {
  let closes = 0;
  render(<AsksFirst holds={false} onClose={() => (closes += 1)} />);
  const settings = part("asks-first") as HTMLDialogElement;
  await userEvent.keyboard("{Escape}");
  expect([settings.open, settings.dataset["cancels"], closes]).toEqual([false, "1", 1]);
});
