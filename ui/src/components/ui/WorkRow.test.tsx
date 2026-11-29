import { render, screen, within } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, PHONE_WINDOW, unmountAll } from "../test-support";
import { Button } from "./Button";
import { WorkRow } from "./WorkRow";

afterEach(unmountAll);

const GREEN = "rgb(91, 227, 154)";
const GOLD = "rgb(242, 184, 75)";

test("the rows under their caption: each with its mark and hidden word, its number, words, chips and note", () => {
  render(
    <WorkRow.List label="Jarvis understood">
      <WorkRow mark="ok">
        <WorkRow.Name>#102</WorkRow.Name>
        <WorkRow.Text>Add CSV export</WorkRow.Text>
        <WorkRow.Tag>acme/demo</WorkRow.Tag>
        <WorkRow.Caption>flow</WorkRow.Caption>
        <WorkRow.Chip>Feature</WorkRow.Chip>
        <WorkRow.Note>proposed</WorkRow.Note>
      </WorkRow>
      <WorkRow mark="ask">
        <WorkRow.Text>Connect acme/other?</WorkRow.Text>
        <Button>Connect</Button>
      </WorkRow>
    </WorkRow.List>,
  );
  const list = screen.getByRole("list", { name: "Jarvis understood" });
  const [understood, connect] = within(list).getAllByRole("listitem");
  expect(understood!.textContent).toBe("✓understood#102Add CSV exportacme/demoflowFeatureproposed");
  expect(getComputedStyle(understood!.firstElementChild!).color).toBe(GREEN);
  expect(getComputedStyle(connect!.firstElementChild!).color).toBe(GOLD);
  expect(understood!.getBoundingClientRect().height).toBeGreaterThanOrEqual(44);
  // Board 4.1 (parity U8): the repository a muted tag in capitals, the flow a plain chip as written.
  const [repo, flow] = [within(understood!).getByText("acme/demo"), within(understood!).getByText("Feature")];
  expect([getComputedStyle(repo).textTransform, getComputedStyle(repo).color]).toEqual(["uppercase", "rgb(143, 166, 186)"]);
  expect(getComputedStyle(flow).textTransform).toBe("none");
});

test("a row wraps on a phone, so nothing leaves the screen", async () => {
  render(
    <WorkRow.List label="Jarvis understood">
      <WorkRow mark="ok">
        <WorkRow.Name>#102</WorkRow.Name>
        <WorkRow.Text>Add CSV export of every order the filter shows to the orders list</WorkRow.Text>
        <WorkRow.Chip>acme/demo</WorkRow.Chip>
        <WorkRow.Caption>flow</WorkRow.Caption>
        <WorkRow.Chip>Feature</WorkRow.Chip>
        <WorkRow.Note>proposed</WorkRow.Note>
      </WorkRow>
    </WorkRow.List>,
  );
  await atWindow(PHONE_WINDOW, () => {
    const row = screen.getByRole("listitem");
    expect(row.scrollWidth).toBeLessThanOrEqual(row.clientWidth);
    expect(row.getBoundingClientRect().right).toBeLessThanOrEqual(390);
  });
});
