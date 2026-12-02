import { render, screen, within } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { ACTIONS_LABEL, ActionsList, ActionsRow } from "./ActionsRow";
import { Button } from "./Button";

afterEach(unmountAll);

test("names its buttons as actions that act at once, in capitals, before them", () => {
  render(
    <ActionsRow>
      <Button>Rescan all</Button>
      <Button variant="primary">Add SSH host</Button>
    </ActionsRow>,
  );
  const group = screen.getByRole("group", { name: ACTIONS_LABEL });
  expect(ACTIONS_LABEL).toBe("Actions · act at once, not staged");
  expect(getComputedStyle(screen.getByText(ACTIONS_LABEL)).textTransform).toBe("uppercase");
  expect([...group.querySelectorAll("button")].map((button) => button.textContent)).toEqual(["Rescan all", "Add SSH host"]);
});

test("a section whose actions head its own list names their subject and verbs; the words still say they act at once", () => {
  render(
    <ActionsRow subject="Paired devices" verbs={["pair", "revoke"]}>
      <Button variant="primary">Pair a device</Button>
    </ActionsRow>,
  );
  const group = screen.getByRole("group", { name: "Paired devices · pair and revoke act at once" });
  expect(group.querySelector("button")?.textContent).toBe("Pair a device");
  expect(getComputedStyle(within(group).getByText("Paired devices · pair and revoke act at once")).textTransform).toBe("uppercase");
  expect(screen.queryByText(ACTIONS_LABEL)).toBeNull();
});

test("one verb, or three, read as a sentence", () => {
  render(
    <>
      <ActionsRow subject="Hosts" verbs={["rescan"]}>
        <Button>Rescan</Button>
      </ActionsRow>
      <ActionsRow subject="Profiles" verbs={["import", "replace", "remove"]}>
        <Button>Import</Button>
      </ActionsRow>
    </>,
  );
  expect(screen.getByRole("group", { name: "Hosts · rescan acts at once" })).toBeTruthy();
  expect(screen.getByRole("group", { name: "Profiles · import, replace and remove act at once" })).toBeTruthy();
});

test("on the phone its buttons wrap inside the row", async () => {
  render(
    <ActionsRow>
      <Button>Rescan all</Button>
      <Button>Add WSL distro Ubuntu-24.04</Button>
      <Button variant="primary">Add SSH host</Button>
    </ActionsRow>,
  );
  await atWindow(PHONE_WINDOW, () => {
    const row = screen.getByRole("group").getBoundingClientRect();
    for (const button of screen.getAllByRole("button")) {
      expect(button.getBoundingClientRect().right).toBeLessThanOrEqual(row.right);
    }
  });
});

test("ActionsList: the same label over a list of bordered actions side by side as the width grows, each its title, its sentence and its button at the line's end", async () => {
  render(
    <ActionsList>
      <ActionsList.Item title="Restart the engine" detail="Workers keep running." data-part="restart">
        <Button>Restart engine</Button>
      </ActionsList.Item>
      <ActionsList.Item title="Quit Jarvis" detail="Stops the engine." data-part="quit">
        <Button variant="danger">Quit</Button>
      </ActionsList.Item>
    </ActionsList>,
  );
  const group = screen.getByRole("group", { name: ACTIONS_LABEL });
  const list = within(group).getByRole("list");
  const items = within(list).getAllByRole("listitem");
  expect(items.map((item) => [item.dataset["part"], item.querySelector("button")?.textContent])).toEqual([
    ["restart", "Restart engine"],
    ["quit", "Quit"],
  ]);
  // Each action is a bordered box of its own (issue #60: side by side as the width grows).
  expect(items.map((item) => [getComputedStyle(item).borderTopColor, getComputedStyle(item).borderTopWidth])).toEqual([
    ["rgb(30, 58, 82)", "1px"],
    ["rgb(30, 58, 82)", "1px"],
  ]);
  await atWindow(DESKTOP_WINDOW, () => {
    // Two at 1440: side by side, so neither button sits a whole window away from its words.
    expect(Math.round(items[1]!.getBoundingClientRect().top)).toBe(Math.round(items[0]!.getBoundingClientRect().top));
    const title = within(items[0]!).getByText("Restart the engine");
    const button = within(items[0]!).getByRole("button");
    expect(button.getBoundingClientRect().left).toBeGreaterThan(title.getBoundingClientRect().right);
    expect(within(items[0]!).getByText("Workers keep running.").getBoundingClientRect().top).toBeGreaterThanOrEqual(title.getBoundingClientRect().bottom);
  });
});

test("ActionsList on the phone: each button stays inside its row", async () => {
  render(
    <ActionsList>
      <ActionsList.Item title="Forget this device's token" detail="Signs this browser out. The desktop still lists this device until it is revoked there.">
        <Button variant="danger">Forget</Button>
      </ActionsList.Item>
    </ActionsList>,
  );
  await atWindow(PHONE_WINDOW, () => {
    const row = screen.getByRole("listitem").getBoundingClientRect();
    expect(screen.getByRole("button").getBoundingClientRect().right).toBeLessThanOrEqual(row.right);
  });
});
