import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { ResourceList } from "./ResourceList";
import { RoomLine } from "./RoomLine";

afterEach(unmountAll);

function renderList() {
  render(
    <ResourceList>
      <ResourceList.Machine tone="known" aria-label="build-box">
        <ResourceList.Head name="build-box" platform="SSH">
          <RoomLine disk="8 GB free" memory="5.2 GB memory free" low="disk" />
        </ResourceList.Head>
        <ResourceList.Groups>
          <ResourceList.Group label="Worktrees · 1 · 3.1 GB" empty="None" data-group="worktrees">
            {[<ResourceList.Line key="gh-9" text="#9 Speed up the search" chip="kept · 21 days" size="3.1 GB" path="/home/user/src/api/.claude/worktrees/gh-9" data-line="gh-9" />]}
          </ResourceList.Group>
          <ResourceList.Group label="Containers · 1" empty="None" data-group="containers">
            {[<ResourceList.Line key="demo-db-1" text="demo-db-1" face="mono" note="postgres" aside="gh-31 · #31" word={{ text: "running", tone: "idle" }} data-line="demo-db-1" />]}
          </ResourceList.Group>
          <ResourceList.Group label="Leftovers · 0" empty="Nothing left behind" note={null} data-group="leftovers">
            {[]}
          </ResourceList.Group>
        </ResourceList.Groups>
      </ResourceList.Machine>
      <ResourceList.Machine tone="unknown" aria-label="nas">
        <ResourceList.Head name="nas" platform={null}>
          <ResourceList.Unreachable>Jarvis cannot reach this machine</ResourceList.Unreachable>
        </ResourceList.Head>
      </ResourceList.Machine>
    </ResourceList>,
  );
}

test("a machine is a named region; its group lists its lines under its caption, or its empty word on a rule", () => {
  renderList();
  const box = screen.getByRole("region", { name: "build-box" });
  const worktrees = box.querySelector("[data-group=worktrees]")!;
  expect(screen.getByRole("list", { name: "Worktrees · 1 · 3.1 GB" })).toBeTruthy();
  expect([...worktrees.querySelectorAll("[data-part]")].map((part) => [part.getAttribute("data-part"), part.textContent])).toEqual([
    ["group-label", "Worktrees · 1 · 3.1 GB"],
    ["text", "#9 Speed up the search"],
    ["chip", "kept · 21 days"],
    ["size", "3.1 GB"],
    ["path", "/home/user/src/api/.claude/worktrees/gh-9"],
  ]);
  const empty = box.querySelector("[data-group=leftovers] [data-part=group-empty]")!;
  expect(empty.textContent).toBe("Nothing left behind");
  expect(getComputedStyle(empty).borderTopWidth).toBe("1px");
});

test("a container's name is mono and its image muted in the body face beside it (board 3.13)", () => {
  renderList();
  const line = document.querySelector("[data-line=demo-db-1]")!;
  const [name, image] = [line.querySelector("[data-part=text]")!, line.querySelector("[data-part=note]")!];
  expect(name.textContent).toBe("demo-db-1 postgres");
  expect(getComputedStyle(name).fontFamily).toContain("Share Tech Mono");
  expect(getComputedStyle(image).fontFamily).toContain("Chakra Petch");
  expect(getComputedStyle(image).color).toBe(getComputedStyle(line.querySelector("[data-part=aside]")!).color);
  expect(line.querySelector("[data-part=word]")!.textContent).toBe("running");
});

test("an unknown machine's edge is dashed red-dim and its line red", () => {
  renderList();
  const nas = screen.getByRole("region", { name: "nas" });
  expect([getComputedStyle(nas).borderTopStyle, getComputedStyle(nas).borderTopColor]).toEqual(["dashed", "rgb(184, 67, 77)"]);
  expect(getComputedStyle(screen.getByText("Jarvis cannot reach this machine")).color).toBe("rgb(255, 90, 102)");
  expect(nas.querySelector("[data-part=platform]")).toBeNull();
});

test("a path wraps after a slash, never cut", () => {
  renderList();
  const path = document.querySelector<HTMLElement>("[data-part=path]")!;
  expect(getComputedStyle(path).textOverflow).not.toBe("ellipsis");
  expect(path.querySelectorAll(":scope > span > span")).toHaveLength(8);
});
