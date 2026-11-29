import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { Button } from "./Button";
import { CardHead } from "./CardHead";

afterEach(unmountAll);

function Head() {
  return (
    <div data-testid="card">
      <CardHead>
        <CardHead.Name data-part="profile-name">globex</CardHead.Name>
        <CardHead.Tag data-part="profile-chip">imported</CardHead.Tag>
        <CardHead.Mono data-part="profile-match">globex-inc/portal, globex-labs/*</CardHead.Mono>
        <CardHead.Actions>
          <Button>Replace</Button>
          <Button>Remove</Button>
        </CardHead.Actions>
      </CardHead>
    </div>
  );
}

test("a card's line: the name, a tag and what follows, and its buttons at the line's end", async () => {
  render(<Head />);
  const name = screen.getByText("globex");
  const tag = screen.getByText("imported");
  expect([name.dataset["part"], tag.dataset["part"]]).toEqual(["profile-name", "profile-chip"]);
  expect(getComputedStyle(name).fontWeight).toBe("600");
  expect([getComputedStyle(tag).textTransform, getComputedStyle(tag).borderTopStyle]).toEqual(["uppercase", "solid"]);
  expect(getComputedStyle(tag).fontFamily).toContain("Share Tech Mono");
  await atWindow(DESKTOP_WINDOW, () => {
    const line = name.parentElement!.getBoundingClientRect();
    const remove = screen.getByRole("button", { name: "Remove" }).getBoundingClientRect();
    expect(Math.round(remove.right)).toBe(Math.round(line.right));
    expect(screen.getByRole("button", { name: "Replace" }).getBoundingClientRect().top).toBe(remove.top);
  });
});

test("its tag is a word, not a touch target: it stays the height of its text on the phone", async () => {
  render(<Head />);
  await atWindow(PHONE_WINDOW, () => {
    const tag = screen.getByText("imported");
    expect(tag.getBoundingClientRect().height).toBeLessThan(30);
    expect(getComputedStyle(tag).minHeight).toMatch(/^(0px|auto)$/);
    const line = tag.parentElement!.getBoundingClientRect();
    for (const button of screen.getAllByRole("button")) {
      expect(button.getBoundingClientRect().right).toBeLessThanOrEqual(line.right);
    }
  });
});

test("its mono words are muted, 12px, and break anywhere (a host's place, a profile's patterns)", () => {
  render(<Head />);
  const words = screen.getByText("globex-inc/portal, globex-labs/*");
  const look = getComputedStyle(words);
  expect([words.dataset["part"], look.fontSize, look.overflowWrap]).toEqual(["profile-match", "12px", "anywhere"]);
  expect(look.fontFamily).toContain("Share Tech Mono");
  expect(look.color).not.toBe(getComputedStyle(screen.getByText("globex")).color);
});
