import { render, screen } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test, vi } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { FilePicker } from "./FilePicker";

afterEach(unmountAll);

const input = () => document.querySelector<HTMLInputElement>("[data-part=file-input]")!;
const shot = () => new File(["png-bytes"], "shot.png", { type: "image/png" });

test("FilePicker's trigger opens its input and hands over the chosen files", async () => {
  const picked: File[][] = [];
  render(
    <FilePicker accept=".png,.pdf" multiple onFiles={(files) => picked.push(files)} data-part="file-input">
      <FilePicker.Trigger aria-label="Attach files">clip</FilePicker.Trigger>
    </FilePicker>,
  );
  const field = input();
  // The one hidden file input, which nobody sees or tabs to: the trigger is the control.
  expect([field.type, field.accept, field.multiple, field.hidden]).toEqual(["file", ".png,.pdf", true, true]);
  const opened = vi.spyOn(field, "click").mockImplementation(() => undefined);

  const trigger = screen.getByRole("button", { name: "Attach files" });
  expect(trigger.getAttribute("type")).toBe("button");
  await userEvent.click(trigger);
  expect(opened).toHaveBeenCalledOnce();

  await userEvent.upload(field, [shot(), new File(["%PDF"], "spec.pdf", { type: "application/pdf" })]);
  expect(picked.map((files) => files.map(({ name }) => name))).toEqual([["shot.png", "spec.pdf"]]);
});

test("FilePicker fires onFiles when the same file is picked twice", async () => {
  const picked: string[][] = [];
  render(
    <FilePicker accept=".png" multiple onFiles={(files) => picked.push(files.map(({ name }) => name))} data-part="file-input">
      <FilePicker.Trigger aria-label="Attach files">clip</FilePicker.Trigger>
    </FilePicker>,
  );

  await userEvent.upload(input(), shot());
  // The value is cleared after each pick, so the browser sees the same file again as a change.
  expect(input().value).toBe("");
  await userEvent.upload(input(), shot());

  expect(picked).toEqual([["shot.png"], ["shot.png"]]);
  expect(input().value).toBe("");
});

test("FilePicker's trigger is the paperclip: a 44 by 42 hit area (44 by 44 on the phone), disabled with its picker", async () => {
  render(
    <FilePicker accept=".png" multiple onFiles={() => undefined}>
      <FilePicker.Trigger aria-label="Attach files" disabled>
        clip
      </FilePicker.Trigger>
    </FilePicker>,
  );
  const trigger = screen.getByRole("button", { name: "Attach files" }) as HTMLButtonElement;
  await atWindow(DESKTOP_WINDOW, () => {
    const box = trigger.getBoundingClientRect();
    expect(box.width).toBeGreaterThanOrEqual(44);
    expect(box.height).toBe(42);
  });
  await atWindow(PHONE_WINDOW, () => expect(trigger.getBoundingClientRect().height).toBe(44));
  expect(trigger.disabled).toBe(true);

  // @ts-expect-error -- an icon-only trigger cannot go unnamed.
  void (<FilePicker.Trigger>clip</FilePicker.Trigger>);
});

test("FilePicker.Trigger outside a FilePicker throws", () => {
  vi.spyOn(console, "error").mockImplementation(() => undefined);
  expect(() => render(<FilePicker.Trigger aria-label="Attach files">clip</FilePicker.Trigger>)).toThrow(
    "FilePicker.Trigger is used outside a FilePicker",
  );
});

test("the paperclip shows its name as a tooltip under a hovering mouse (spec item 11)", async () => {
  render(
    <FilePicker accept=".png" multiple={false} onFiles={() => {}}>
      <FilePicker.Trigger aria-label="Attach files">clip</FilePicker.Trigger>
    </FilePicker>,
  );
  const trigger = screen.getByRole("button", { name: "Attach files" });
  // Beside it, untied: it says only the name.
  expect(trigger.hasAttribute("aria-describedby")).toBe(false);
  const tip = trigger.nextElementSibling as HTMLElement | null;
  expect(tip?.textContent).toBe("Attach files");

  await userEvent.hover(trigger);

  expect(tip?.checkVisibility()).toBe(true);
});
