import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, PHONE_WINDOW, unmountAll } from "../test-support";
import { Label } from "./Label";

afterEach(unmountAll);

test("Label is the small mono caption, as a span by default", () => {
  render(
    <>
      <Label>Checked</Label>
      <Label as="p" data-part="hive-label">
        Hive
      </Label>
    </>,
  );
  const caption = screen.getByText("Checked");
  expect(caption.localName).toBe("span");
  expect(getComputedStyle(caption).textTransform).toBe("uppercase");
  expect(getComputedStyle(caption).color).toBe("rgb(143, 166, 186)");
  expect(screen.getByText("Hive").localName).toBe("p");
  expect(screen.getByText("Hive").dataset["part"]).toBe("hive-label");
});

test("Label's accent tone is the cyan caption of a pane of what the user granted", () => {
  render(<Label tone="accent">Always allowed in acme/demo</Label>);
  expect(getComputedStyle(screen.getByText("Always allowed in acme/demo")).color).toBe("rgb(79, 216, 255)");
});

// A head that must hold one line on a phone (board 7.6's folded hive): the caption keeps its 12px there.
test("a_small_label_keeps_its_size_on_a_phone", async () => {
  render(
    <>
      <Label size="small">Hive · 39 items</Label>
      <Label>Show</Label>
    </>,
  );
  await atWindow(PHONE_WINDOW, () => {
    expect(getComputedStyle(screen.getByText("Hive · 39 items")).fontSize).toBe("12px");
    expect(getComputedStyle(screen.getByText("Show")).fontSize).toBe("14px");
  });
});

test("Label's success tone is board 4.3's green Understood", () => {
  render(<Label tone="success">Understood</Label>);
  expect(getComputedStyle(screen.getByText("Understood")).color).toBe("rgb(91, 227, 154)");
});

test("Label's plain tone is board 6.3's Batches caption, in the text colour", () => {
  render(<Label tone="plain">Batches</Label>);
  expect(getComputedStyle(screen.getByText("Batches")).color).toBe("rgb(220, 234, 245)");
});

test("Label's attention tone is board R.3's gold Needs you caption", () => {
  render(<Label tone="attention">Needs you (20)</Label>);
  expect(getComputedStyle(screen.getByText("Needs you (20)")).color).toBe("rgb(242, 184, 75)");
});
