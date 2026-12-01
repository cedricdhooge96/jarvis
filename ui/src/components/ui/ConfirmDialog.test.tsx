import { render, screen, within } from "@testing-library/react";
import { useRef, useState } from "react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { Button } from "./Button";
import { ConfirmDialog } from "./ConfirmDialog";
import { Switch } from "./Switch";

afterEach(unmountAll);

function Harness({ log }: { log: string[] }) {
  const [open, setOpen] = useState(false);
  const opener = useRef<HTMLButtonElement>(null);
  return (
    <>
      <Button ref={opener} onClick={() => setOpen(true)}>
        Remove
      </Button>
      <ConfirmDialog
        open={open}
        title="Remove the profile acme?"
        confirmLabel="Remove"
        onConfirm={() => {
          log.push("confirm");
          setOpen(false);
        }}
        onCancel={() => {
          log.push("cancel");
          setOpen(false);
        }}
        returnFocus={opener}
        data-part="confirm"
      />
    </>
  );
}

test("ConfirmDialog confirms on its button and cancels on Escape", async () => {
  const log: string[] = [];
  render(<Harness log={log} />);
  const opener = screen.getByRole("button", { name: "Remove" });

  await userEvent.click(opener);
  const dialog = screen.getByRole("dialog", { name: "Remove the profile acme?" }) as HTMLDialogElement;
  expect(dialog.matches(":modal")).toBe(true);
  expect(dialog.dataset["part"]).toBe("confirm");
  // No form of its own: it opens inside another dialog's form (Ruling 17b).
  expect(dialog.querySelector("form")).toBeNull();
  const buttons = [...dialog.querySelectorAll("button")].map((button) => [button.textContent, button.type, button.dataset["action"]]);
  expect(buttons).toEqual([
    ["Cancel", "button", "cancel"],
    ["Remove", "button", "confirm"],
  ]);

  await userEvent.click(within(dialog).getByRole("button", { name: "Remove" }));
  expect([log, dialog.open, document.activeElement]).toEqual([["confirm"], false, opener]);

  await userEvent.click(opener);
  await userEvent.keyboard("{Escape}");
  expect([log, dialog.open, document.activeElement]).toEqual([["confirm", "cancel"], false, opener]);

  await userEvent.click(opener);
  await userEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  expect([log, dialog.open, document.activeElement]).toEqual([["confirm", "cancel", "cancel"], false, opener]);
});

test("its no can carry its own words: Keep editing", async () => {
  const log: string[] = [];
  render(
    <ConfirmDialog
      open
      title="Discard 2 changes?"
      confirmLabel="Discard"
      cancelLabel="Keep editing"
      onConfirm={() => log.push("confirm")}
      onCancel={() => log.push("cancel")}
      returnFocus={{ current: null }}
    />,
  );

  await userEvent.click(within(screen.getByRole("dialog", { name: "Discard 2 changes?" })).getByRole("button", { name: "Keep editing" }));

  expect(log).toEqual(["cancel"]);
});

test("a danger question says yes in the danger look, and no in the plain one", () => {
  render(<ConfirmDialog open tone="danger" title="Discard 1 change?" confirmLabel="Discard" cancelLabel="Keep editing" onConfirm={() => undefined} onCancel={() => undefined} returnFocus={{ current: null }} />);
  const look = (action: string) => getComputedStyle(document.querySelector<HTMLElement>(`[data-action=${action}]`)!).borderTopColor;
  expect(look("confirm")).toBe("rgb(255, 90, 102)");
  expect(look("cancel")).not.toBe("rgb(255, 90, 102)");
});

test("its detail says what a yes does, under the question, which alone names the dialog", () => {
  render(
    <ConfirmDialog
      open
      title="Close epic #40?"
      detail="2 Items go on as loose work. 3 Items wait for your Yes."
      confirmLabel="Close the batch"
      onConfirm={() => undefined}
      onCancel={() => undefined}
      returnFocus={{ current: null }}
    />,
  );
  const dialog = screen.getByRole("dialog", { name: "Close epic #40?" });
  expect(within(dialog).getByText("2 Items go on as loose work. 3 Items wait for your Yes.").dataset["part"]).toBe("confirm-detail");
});

test("a choice that goes with the yes sits between the detail and the buttons (issue #14)", async () => {
  function WithChoice() {
    const [on, setOn] = useState(false);
    return (
      <ConfirmDialog open title="Close epic #40?" detail="Jarvis stops the start of 3 Items." confirmLabel="Close the batch" onConfirm={() => undefined} onCancel={() => undefined} returnFocus={{ current: null }}>
        <Switch checked={on} label="Drop their Questions" onCheckedChange={setOn} />
      </ConfirmDialog>
    );
  }
  render(<WithChoice />);
  const dialog = screen.getByRole("dialog", { name: "Close epic #40?" });
  const choice = within(dialog).getByRole("switch", { name: /Drop their Questions/ });
  const detail = within(dialog).getByText("Jarvis stops the start of 3 Items.");
  const confirm = within(dialog).getByRole("button", { name: "Close the batch" });
  expect(detail.compareDocumentPosition(choice) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(choice.compareDocumentPosition(confirm) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  await userEvent.click(choice);
  expect(choice).toHaveAttribute("aria-checked", "true");
});
