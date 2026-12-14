import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { MonoChip } from "./MonoChip";

afterEach(unmountAll);

test("MonoChip is the start screen's bordered mono chip, attention for what the viewer should check", () => {
  render(
    <>
      <MonoChip>/fix-issue</MonoChip>
      <MonoChip tone="attention">confirm chase.via</MonoChip>
    </>,
  );
  const plain = screen.getByText("/fix-issue");
  const gold = screen.getByText("confirm chase.via");

  expect([plain.localName, gold.localName]).toEqual(["span", "span"]);
  expect([getComputedStyle(plain).borderColor, getComputedStyle(plain).color]).toEqual(["rgb(30, 58, 82)", "rgb(220, 234, 245)"]);
  expect([getComputedStyle(gold).borderColor, getComputedStyle(gold).color]).toEqual(["rgb(242, 184, 75)", "rgb(242, 184, 75)"]);
  // The attachment chip it cascades over: 44px tall on the field colour, 3px by 8px, mono 12px.
  const style = getComputedStyle(plain);
  expect([style.minHeight, style.padding, style.fontSize, style.backgroundColor]).toEqual(["44px", "3px 8px", "12px", "rgb(5, 9, 15)"]);
  expect(style.fontFamily).toMatch(/^"Share Tech Mono"/);
});

test("MonoChip.Owner words each owner's tone on the cyan-dim edge, at its line's height", () => {
  render(
    <>
      <MonoChip.Owner tone="progress">JARVIS</MonoChip.Owner>
      <MonoChip.Owner tone="danger">JARVIS!</MonoChip.Owner>
      <MonoChip.Owner tone="progress">CI</MonoChip.Owner>
      <MonoChip.Owner tone="attention">YOU</MonoChip.Owner>
    </>,
  );
  const CYAN_DIM = "rgb(42, 143, 176)";
  const look = (text: string) => {
    const style = getComputedStyle(screen.getByText(text));
    return [style.borderTopColor, style.color, style.borderTopWidth, style.clipPath];
  };
  expect(look("JARVIS")).toEqual([CYAN_DIM, "rgb(79, 216, 255)", "1px", "none"]);
  expect(look("JARVIS!")).toEqual([CYAN_DIM, "rgb(255, 90, 102)", "1px", "none"]);
  expect(look("CI")).toEqual([CYAN_DIM, "rgb(79, 216, 255)", "1px", "none"]);
  expect(look("YOU")).toEqual([CYAN_DIM, "rgb(242, 184, 75)", "1px", "none"]);
  const chip = screen.getByText("CI");
  expect(getComputedStyle(chip).minHeight).not.toBe("44px");
  expect(chip.getBoundingClientRect().height).toBeLessThan(30);
});

test("MonoChip.Done is board 6.2's green chip (.chip.ok) at its line's height: a merged Item's word in its history head", () => {
  render(<MonoChip.Done data-testid="done">Merged</MonoChip.Done>);
  const look = getComputedStyle(screen.getByTestId("done"));
  expect([look.color, look.borderTopColor, look.borderTopWidth, look.minHeight]).toEqual(["rgb(91, 227, 154)", "rgb(91, 227, 154)", "1px", "0px"]);
});

test("MonoChip.Source is board 3.5's chip of where a setup row comes from: found green, a guess, a gap to fill and set here gold, an optional row and the default muted", () => {
  render(
    <>
      <MonoChip.Source source="found">Found · package-lock.json</MonoChip.Source>
      <MonoChip.Source source="proposed">Proposed</MonoChip.Source>
      <MonoChip.Source source="set this or leave it">set this or leave it</MonoChip.Source>
      <MonoChip.Source source="needs you">Needs you</MonoChip.Source>
      <MonoChip.Source source="default">Default</MonoChip.Source>
      <MonoChip.Source source="set here">Set here</MonoChip.Source>
    </>,
  );
  const look = (text: string) => {
    const chip = screen.getByText(text);
    const style = getComputedStyle(chip);
    return [chip.dataset["part"], chip.dataset["source"], style.borderTopColor, style.color];
  };
  const GOLD = "rgb(242, 184, 75)";
  expect(look("Found · package-lock.json")).toEqual(["source", "found", "rgb(91, 227, 154)", "rgb(91, 227, 154)"]);
  expect(look("Proposed")).toEqual(["source", "proposed", GOLD, GOLD]);
  // Decision D9 U4 B: an optional row left empty asks nothing of the user, so its chip is muted, as the default's.
  expect(look("set this or leave it")).toEqual(["source", "set this or leave it", "rgb(30, 58, 82)", "rgb(143, 166, 186)"]);
  expect(look("Needs you")).toEqual(["source", "needs you", GOLD, GOLD]);
  expect(look("Default")).toEqual(["source", "default", "rgb(30, 58, 82)", "rgb(143, 166, 186)"]);
  // Decision D9 U2 A: SET HERE is gold, as board 3.11 (cyan stays free for a later phase's MY DEFAULT).
  expect(look("Set here")).toEqual(["source", "set here", GOLD, GOLD]);
  // In capitals, as the board's chips, and at its line's height: no touch target.
  const chip = getComputedStyle(screen.getByText("Proposed"));
  expect([chip.textTransform, chip.minHeight]).toEqual(["uppercase", "0px"]);
});

test("MonoChip.Fact is the plain chip at its line's height: board 4.4's fixed Feature flow chip, no touch target", () => {
  render(<MonoChip.Fact data-testid="flow">Feature</MonoChip.Fact>);
  const look = getComputedStyle(screen.getByTestId("flow"));
  expect([look.borderTopWidth, look.minHeight, look.display]).toEqual(["1px", "0px", "flex"]);
});

test("MonoChip.Tag is a neutral tag (a repository, a batch): in capitals and muted, as the card heads' tags (parity U8)", () => {
  render(<MonoChip.Tag data-testid="repo">acme/demo</MonoChip.Tag>);
  const look = getComputedStyle(screen.getByTestId("repo"));
  expect([look.textTransform, look.color, look.borderTopColor, look.minHeight, look.display]).toEqual(["uppercase", "rgb(143, 166, 186)", "rgb(30, 58, 82)", "0px", "flex"]);
});

test("MonoChip.Outcome says what an Item of a batch came to (board 6.3): merged green, skipped muted, blocked red, in capitals", () => {
  render(
    <>
      <MonoChip.Outcome outcome="merged" />
      <MonoChip.Outcome outcome="skipped" />
      <MonoChip.Outcome outcome="blocked" />
    </>,
  );
  const look = (word: string) => {
    const style = getComputedStyle(screen.getByText(word));
    return [style.borderTopColor, style.color, style.textTransform];
  };
  expect(look("merged")).toEqual(["rgb(91, 227, 154)", "rgb(91, 227, 154)", "uppercase"]);
  expect(look("skipped")).toEqual(["rgb(30, 58, 82)", "rgb(143, 166, 186)", "uppercase"]);
  expect(look("blocked")).toEqual(["rgb(255, 90, 102)", "rgb(255, 90, 102)", "uppercase"]);
  expect(screen.getByText("blocked").dataset["outcome"]).toBe("blocked");
});

test("MonoChip.Outcome's noPr reads NO PR in green: an Item done without a PR (issue #90)", () => {
  render(<MonoChip.Outcome outcome="noPr" />);
  const chip = screen.getByText("no PR");
  expect(chip.dataset["outcome"]).toBe("noPr");
  const style = getComputedStyle(chip);
  expect([style.borderTopColor, style.color, style.textTransform]).toEqual(["rgb(91, 227, 154)", "rgb(91, 227, 154)", "uppercase"]);
});

// Task 19b (board R.0, colour says who acts): an approval and a take over green as MERGE?, a change request cyan on the
// cyan-dim ring as WAITING FOR (the author acts), a comment muted (nobody's move).
test("MonoChip.Outcome draws a review round's outcomes by who acts", () => {
  render(
    <>
      <MonoChip.Outcome outcome="approved" />
      <MonoChip.Outcome outcome="takenOver" />
      <MonoChip.Outcome outcome="changesAsked" />
      <MonoChip.Outcome outcome="commented" />
    </>,
  );
  const look = (text: string) => {
    const style = getComputedStyle(screen.getByText(text));
    return [style.borderTopColor, style.color];
  };
  const GREEN = "rgb(91, 227, 154)";
  expect(look("approved")).toEqual([GREEN, GREEN]);
  expect(look("taken over")).toEqual([GREEN, GREEN]);
  expect(look("changes asked")).toEqual(["rgb(42, 143, 176)", "rgb(79, 216, 255)"]);
  expect(look("commented")).toEqual(["rgb(30, 58, 82)", "rgb(143, 166, 186)"]);
});

// Board R.6: a deep review's thread whose finding blocks, in the risk's orange, at its line's height.
test("MonoChip.Blocks marks a draft thread that blocks", () => {
  render(<MonoChip.Blocks />);
  const style = getComputedStyle(screen.getByText("Blocks"));
  expect([style.borderTopColor, style.color, style.textTransform]).toEqual(["rgb(255, 140, 66)", "rgb(255, 140, 66)", "uppercase"]);
});

test("MonoChip.State says a machine's state in board 0.1's capitals: red when gone, gold when it waits for a tick", () => {
  render(
    <>
      <MonoChip.State tone="danger">gone</MonoChip.State>
      <MonoChip.State tone="attention">not ticked</MonoChip.State>
    </>,
  );
  const gone = screen.getByText("gone");
  const unticked = screen.getByText("not ticked");
  expect([getComputedStyle(gone).textTransform, getComputedStyle(unticked).textTransform]).toEqual(["uppercase", "uppercase"]);
  expect(getComputedStyle(gone).color).not.toBe(getComputedStyle(unticked).color);
});

test("MonoChip.State in green says a state that holds by itself: Tailscale found, a device paired by itself (board 7.4)", () => {
  render(<MonoChip.State tone="success">paired by itself</MonoChip.State>);
  const chip = screen.getByText("paired by itself");
  expect([getComputedStyle(chip).color, getComputedStyle(chip).borderTopColor, getComputedStyle(chip).textTransform]).toEqual(["rgb(91, 227, 154)", "rgb(91, 227, 154)", "uppercase"]);
});

test("MonoChip.Word draws a desk row's words in the colour of who acts (board R.0)", () => {
  render(
    <>
      <MonoChip.Word look="review" word="REVIEW?" />
      <MonoChip.Word look="others" word="WAITING FOR" sub="CI" />
      <MonoChip.Word look="idle" word="TODO" sub="READING" />
      <MonoChip.Word look="merge" word="MERGE?" />
      <MonoChip.Word look="merged" word="MERGED" />
    </>,
  );
  const review = screen.getByText("REVIEW?");
  expect([getComputedStyle(review).borderColor, getComputedStyle(review).color, getComputedStyle(review).backgroundColor]).toEqual(["rgb(242, 184, 75)", "rgb(242, 184, 75)", "rgb(23, 19, 10)"]);
  const others = screen.getByText(/WAITING FOR/);
  expect(others.textContent).toBe("WAITING FOR · CI");
  expect([getComputedStyle(others).borderColor, getComputedStyle(others).color]).toEqual(["rgb(42, 143, 176)", "rgb(79, 216, 255)"]);
  expect(getComputedStyle(screen.getByText("READING")).color).toBe("rgb(79, 216, 255)");
  expect(getComputedStyle(screen.getByText(/^TODO/)).color).toBe("rgb(143, 166, 186)");
  expect(getComputedStyle(screen.getByText("MERGE?")).backgroundColor).toBe("rgb(12, 31, 22)");
  expect(getComputedStyle(screen.getByText("MERGED")).color).toBe("rgb(127, 211, 165)");
});
