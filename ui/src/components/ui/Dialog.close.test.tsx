import { render } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { Dialog, type CloseReason } from "./Dialog";

/*
 * Why a dialog closed by itself (`onClose`'s reason): `asked` when the page answered the request
 * (an Escape, or a `cancel` it could refuse and let through), `forced` for a close it could not
 * refuse (Chromium's close watcher allows one refusal per user activation: Android's second system
 * Back) or one with no request before it. A file of its own: no press of an earlier test hands
 * these an activation.
 */

afterEach(unmountAll);

/** A page dialog that records each reason it closed with; `refuses` is what `onCancel` answers. */
function mount(part: string, refuses: boolean): { dialog: HTMLDialogElement; reasons: CloseReason[] } {
  const reasons: CloseReason[] = [];
  render(
    <Dialog open onClose={(reason) => reasons.push(reason)} onCancel={() => !refuses} returnFocus={{ current: null }} size="page" data-part={part}>
      <Dialog.Title>Settings</Dialog.Title>
    </Dialog>,
  );
  return { dialog: document.querySelector<HTMLDialogElement>(`[data-part=${part}]`)!, reasons };
}

test("a cancel the page may not refuse closes it as forced: its onCancel is not asked", async () => {
  const { dialog, reasons } = mount("forced-cancel", true);

  // What Chromium does once it no longer lets the page refuse: a `cancel` that is not cancelable, then the close.
  dialog.dispatchEvent(new Event("cancel", { cancelable: false }));
  dialog.close();

  await expect.poll(() => reasons).toEqual(["forced"]);
});

test("a close with no request before it is forced", async () => {
  const { dialog, reasons } = mount("plain-close", true);

  dialog.close();

  await expect.poll(() => reasons).toEqual(["forced"]);
});

test("a cancel the page could refuse and let through closes it as asked", async () => {
  const { dialog, reasons } = mount("let-through", false);

  dialog.dispatchEvent(new Event("cancel", { cancelable: true }));
  dialog.close();

  await expect.poll(() => reasons).toEqual(["asked"]);
});

/** A dialog whose `open` the test sets, as a caller's follows `onClose`; every reason it closed with. */
function Reopens({ open, reasons }: { open: boolean; reasons: CloseReason[] }) {
  return (
    <Dialog open={open} onClose={(reason) => reasons.push(reason)} onCancel={() => true} returnFocus={{ current: null }} size="page" data-part="reopens">
      <Dialog.Title>Settings</Dialog.Title>
    </Dialog>
  );
}

/** Mounts `Reopens` open, closes it by its own Escape (`asked`) and opens it again; `drop` loses that close's `close` event, as a runtime may. */
async function closedByItsOwnEscapeThenReopened(drop: boolean) {
  const reasons: CloseReason[] = [];
  const { rerender } = render(<Reopens open reasons={reasons} />);
  const dialog = document.querySelector<HTMLDialogElement>("[data-part=reopens]")!;
  let dropped = 0;
  const dropper = (event: Event) => {
    if (event.target === dialog) {
      dropped += 1;
      event.stopImmediatePropagation();
    }
  };
  if (drop) {
    window.addEventListener("close", dropper, { capture: true });
  }
  await userEvent.keyboard("{Escape}");
  expect([dialog.open, reasons]).toEqual([false, ["asked"]]);
  if (drop) {
    await expect.poll(() => dropped).toBe(1);
    window.removeEventListener("close", dropper, { capture: true });
  }
  // The caller follows: closed, then opened again.
  rerender(<Reopens open={false} reasons={reasons} />);
  rerender(<Reopens open reasons={reasons} />);
  expect(dialog.open).toBe(true);
  return { dialog, reasons };
}

/** A task, then a frame: any `close` event still queued has come by then. */
const settled = () => new Promise((done) => setTimeout(() => requestAnimationFrame(() => setTimeout(done, 0)), 0));

test("after its own close and a reopen, a close the browser makes with no request is reported once, as forced", async () => {
  const { dialog, reasons } = await closedByItsOwnEscapeThenReopened(false);

  dialog.close();

  await expect.poll(() => reasons).toEqual(["asked", "forced"]);
  await settled();
  expect(reasons).toEqual(["asked", "forced"]);
});

test("after its own close and a reopen, a cancel the page may not refuse and its close are reported once, as forced", async () => {
  const { dialog, reasons } = await closedByItsOwnEscapeThenReopened(false);

  dialog.dispatchEvent(new Event("cancel", { cancelable: false }));
  dialog.close();

  await expect.poll(() => reasons).toEqual(["asked", "forced"]);
  await settled();
  expect(reasons).toEqual(["asked", "forced"]);
});

test("after its own close and a reopen, a cancelable cancel nothing refuses closes it as asked", async () => {
  const { dialog, reasons } = await closedByItsOwnEscapeThenReopened(false);

  dialog.dispatchEvent(new Event("cancel", { cancelable: true }));
  dialog.close();

  await expect.poll(() => reasons).toEqual(["asked", "asked"]);
});

test("a close event lost after its own close does not swallow the next close the browser makes", async () => {
  const { dialog, reasons } = await closedByItsOwnEscapeThenReopened(true);

  dialog.close();

  await expect.poll(() => reasons).toEqual(["asked", "forced"]);
  expect(dialog.open).toBe(false);
});

test("an Escape the page lets through closes it as asked", async () => {
  const { dialog, reasons } = mount("escape-through", false);

  await userEvent.keyboard("{Escape}");

  await expect.poll(() => reasons).toEqual(["asked"]);
  expect(dialog.open).toBe(false);
});
