import { render, screen, within } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { Button } from "./Button";
import { MonoChip } from "./MonoChip";
import { Report } from "./Report";

afterEach(unmountAll);

test("Report is board 6.3's card: a region named by its head, green edge, counts in their tones, rows, a note and actions", () => {
  render(
    <Report>
      <Report.Head title="BATCH epic #40 · DONE" time="2 days 3 h" />
      <Report.Tallies>
        <Report.Tally count={8} word="merged" tone="success" />
        <Report.Tally count={1} word="skipped" tone="idle" />
        <Report.Tally count={0} word="blocked" tone="danger" />
      </Report.Tallies>
      <Report.Rows label="Each Item">
        <Report.Row name="#102" title="Add CSV export" link="PR #118" outcome={<MonoChip.Outcome outcome="merged" />} />
        <Report.Row name="#33" title="Log slow queries" link="—" outcome={<MonoChip.Outcome outcome="blocked" />}>
          <Report.Reason action={<Button>Retry</Button>}>the migration conflicts with #29</Report.Reason>
        </Report.Row>
      </Report.Rows>
      <Report.Note tone="success">Left behind: nothing.</Report.Note>
      <Report.Actions>
        <Button>Copy as text</Button>
      </Report.Actions>
    </Report>,
  );
  const card = screen.getByRole("region", { name: "BATCH epic #40 · DONE" });
  expect(getComputedStyle(card).borderTopColor).toBe("rgb(91, 227, 154)");
  expect(getComputedStyle(card).backgroundColor).toBe("rgb(11, 22, 34)");
  expect(getComputedStyle(within(card).getByRole("heading")).fontFamily).toMatch(/^Orbitron/);
  const numbers = [...card.querySelectorAll("[data-tally] dd")].map((number) => [number.textContent, getComputedStyle(number).color]);
  expect(numbers).toEqual([
    ["8", "rgb(91, 227, 154)"],
    ["1", "rgb(143, 166, 186)"],
    ["0", "rgb(255, 90, 102)"],
  ]);
  const rows = within(within(card).getByRole("list", { name: "Each Item" })).getAllByRole("listitem");
  expect(rows.map((row) => row.querySelector("[data-outcome]")?.textContent)).toEqual(["merged", "blocked"]);
  expect(getComputedStyle(rows[1]!.querySelector("[data-outcome]")!).color).toBe("rgb(255, 90, 102)");
  expect(getComputedStyle(within(rows[1]!).getByText("the migration conflicts with #29")).color).toBe("rgb(255, 90, 102)");
  expect(getComputedStyle(within(card).getByText("Left behind: nothing.")).color).toBe("rgb(91, 227, 154)");
});

test("Report.Writes lists an Item done without a PR's why, muted, and each write, a URL as a link (issue #90)", () => {
  render(<Report.Writes why="the epic asked only for its sub-issues." writes={["https://github.com/acme/demo/issues/41", "a comment on #40"]} />);
  expect(getComputedStyle(screen.getByText("the epic asked only for its sub-issues.")).color).toBe("rgb(143, 166, 186)");
  const writes = within(screen.getByRole("list", { name: "What it wrote" })).getAllByRole("listitem");
  expect(writes.map((write) => write.textContent)).toEqual(["https://github.com/acme/demo/issues/41", "a comment on #40"]);
  expect(within(writes[0]!).getByRole("link").getAttribute("href")).toBe("https://github.com/acme/demo/issues/41");
  expect(within(writes[1]!).queryByRole("link")).toBeNull();
});

test("Report.Tokens says an Item's tokens on a muted mono line (issue #96)", () => {
  render(<Report.Tokens>1k tokens: 7 Implement, tests first 1k</Report.Tokens>);
  const line = screen.getByText("1k tokens: 7 Implement, tests first 1k");
  expect(line.getAttribute("data-part")).toBe("tokens");
  expect(getComputedStyle(line).color).toBe("rgb(143, 166, 186)");
  expect(getComputedStyle(line).fontFamily).not.toMatch(/^Orbitron/);
});

test("Report.Hand is a row of the steps done by hand: the Item's number, what was done, when in a muted mono caption, and its action (issue #154)", () => {
  render(
    <Report.Rows label="Done by hand">
      <Report.Hand name="#102" what="Pressed Retry" when="10:05" action={<Button>Copy as RCA row</Button>} />
    </Report.Rows>,
  );
  const row = within(screen.getByRole("list", { name: "Done by hand" })).getByRole("listitem");
  expect(within(row).getByText("#102")).toBeVisible();
  expect(within(row).getByText("Pressed Retry")).toBeVisible();
  const when = within(row).getByText("10:05");
  expect(getComputedStyle(when).color).toBe("rgb(143, 166, 186)");
  expect(getComputedStyle(when).fontFamily).not.toMatch(/^Orbitron/);
  expect(within(row).getByRole("button", { name: "Copy as RCA row" })).toBeVisible();
});

test("Report.Note's idle tone is muted: a report with nothing to do", () => {
  render(<Report.Note tone="idle">Nothing to do.</Report.Note>);
  expect(getComputedStyle(screen.getByText("Nothing to do.")).color).toBe("rgb(143, 166, 186)");
});

test("Report.Cell names the cell an Item's Worker ran on, muted; above the limit in red, saying so (issue #107)", () => {
  render(<Report.Cell ranOn="sonnet, medium" limit="within" />);
  expect(getComputedStyle(screen.getByText("ran on sonnet, medium")).color).toBe("rgb(143, 166, 186)");
  render(<Report.Cell ranOn="opus, high" limit="above" />);
  expect(getComputedStyle(screen.getByText("ran on opus, high · above the limit")).color).toBe("rgb(255, 90, 102)");
});
