import { render, screen, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { changesOf, EMPTY_DRAFT, stage } from "../../model/settings/draft";
import { search } from "../../model/settings/find";
import { shownSettings } from "../../model/settings/rows";
import { sectionRows } from "../../model/settings/sections";
import { settingsOf } from "../../model/settings/settings";
import { viewOf } from "../../model/settings/test-support";
import type { SettingsView } from "../../model/settings/view";
import { unmountAll } from "../test-support";
import { SearchResults } from "./SearchResults";

afterEach(unmountAll);

/** What the dialog hands SearchResults for `query`. */
function resultsOf(view: SettingsView, query: string, draft = EMPTY_DRAFT) {
  const found = search(view, query);
  const rows = sectionRows(view, draft);
  return {
    settings: shownSettings(found.settings, draft, changesOf(view, draft)),
    sections: found.sections.map((id) => rows.find((row) => row.id === id)!),
  };
}

const links = () => [...document.querySelectorAll<HTMLElement>("[data-setting-link]")].map((each) => each.dataset["settingLink"]);
const sectionLinks = () => [...document.querySelectorAll<HTMLElement>("[data-action=open-section]")].map((each) => each.dataset["section"]);

test("the settings found are link rows with no Use default, and the sections found are links to them", async () => {
  const view = viewOf();
  const pairByItself = settingsOf(view).find((each) => each.key === "remote.pairByItself")!;
  const opened: string[] = [];
  render(<SearchResults query="tailscale" {...resultsOf(view, "tailscale", stage(EMPTY_DRAFT, pairByItself, false))} onOpen={(key) => opened.push(key)} onOpenSection={(id) => opened.push(id)} />);

  expect(screen.getByRole("region", { name: '1 setting matches "tailscale"' }).dataset["part"]).toBe("search-results");
  expect(links()).toEqual(["remote.pairByItself"]);
  const row = document.querySelector<HTMLElement>('[data-setting-link="remote.pairByItself"]')!;
  expect([row.querySelector("[data-part=crumb]")?.textContent, row.querySelector("[data-part=staged-mark]")?.textContent]).toEqual(["REMOTE HUD", "on → off"]);
  expect(row.querySelector("[data-action=use-default]")).toBeNull();
  expect(sectionLinks()).toEqual(["remote"]);

  await userEvent.click(within(row).getByRole("button", { name: /Pair by itself/ }));
  await userEvent.click(document.querySelector<HTMLElement>("[data-action=open-section][data-section=remote]")!);
  expect(opened).toEqual(["remote.pairByItself", "remote"]);
});

test("a section with no setting is found by its word", () => {
  render(<SearchResults query="quit" {...resultsOf(viewOf(), "quit")} onOpen={() => undefined} onOpenSection={() => undefined} />);

  expect([links(), sectionLinks()]).toEqual([[], ["quit"]]);
});

test("a query that finds nothing says so", () => {
  render(<SearchResults query="xyzzy" {...resultsOf(viewOf(), "xyzzy")} onOpen={() => undefined} onOpenSection={() => undefined} />);

  expect(screen.getByRole("region", { name: 'Nothing matches "xyzzy"' }).dataset["part"]).toBe("search-results");
});
