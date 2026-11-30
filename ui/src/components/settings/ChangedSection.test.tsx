import { render, screen, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { changesOf, EMPTY_DRAFT, stage } from "../../model/settings/draft";
import { changedFromDefault } from "../../model/settings/find";
import { shownSettings } from "../../model/settings/rows";
import { settingsOf } from "../../model/settings/settings";
import { gatewayOf, repoDoc, viewOf } from "../../model/settings/test-support";
import type { SettingsView } from "../../model/settings/view";
import { unmountAll } from "../test-support";
import { ChangedSection } from "./ChangedSection";

afterEach(unmountAll);

/** Changed's rows of `view` with `draft`, as the dialog hands them. */
function changedOf(view: SettingsView, draft = EMPTY_DRAFT) {
  return shownSettings(changedFromDefault(view, draft), draft, changesOf(view, draft));
}

const link = (key: string) => document.querySelector<HTMLElement>(`[data-setting-link="${key}"]`)!;
const links = () => [...document.querySelectorAll<HTMLElement>("[data-setting-link]")].map((each) => each.dataset["settingLink"]);

test("each setting off its default or staged is a link row: its crumb, label and value, old → staged when staged, and Use default", async () => {
  const view = viewOf({ inbox: [repoDoc("acme/demo", { workerCeiling: "c2/high" })], gateway: gatewayOf({ pairByItself: false }) });
  const floor = settingsOf(view).find((each) => each.key === "repo:acme/demo:workerFloor")!;
  const draft = stage(EMPTY_DRAFT, floor, "c2/medium");
  const opened: string[] = [];
  const defaulted: string[] = [];
  render(<ChangedSection settings={changedOf(view, draft)} onOpen={(key) => opened.push(key)} onUseDefault={(key) => defaulted.push(key)} />);

  expect(screen.getByRole("region", { name: "Changed from default" }).dataset["part"]).toBe("changed");
  expect(links()).toEqual(["repo:acme/demo:workerFloor", "repo:acme/demo:workerCeiling", "remote.pairByItself"]);
  const ceiling = link("repo:acme/demo:workerCeiling");
  expect(ceiling.querySelector("[data-part=crumb]")?.textContent).toBe("REPOSITORIES › acme/demo");
  expect(ceiling.querySelector("[data-part=label]")?.textContent).toBe("Highest model");
  expect(ceiling.querySelector("[data-part=mark]")?.textContent).toBe("sonnet, high");
  expect(link("repo:acme/demo:workerFloor").querySelector("[data-part=staged-mark]")?.textContent).toBe("default (haiku, medium) → sonnet, medium");
  expect(link("remote.pairByItself").querySelector("[data-part=mark]")?.textContent).toBe("off");

  await userEvent.click(within(ceiling).getByRole("button", { name: /^REPOSITORIES › acme\/demo Highest model/ }));
  await userEvent.click(within(link("remote.pairByItself")).getByRole("button", { name: "Use default for Pair by itself" }));
  expect([opened, defaulted]).toEqual([["repo:acme/demo:workerCeiling"], ["remote.pairByItself"]]);
  // No control of the setting itself here (S10): the links and Use default are all it has.
  expect(document.querySelectorAll("[role=radio], [role=switch], input")).toHaveLength(0);
});

test("a row staged to its default already has no Use default to press", () => {
  const view = viewOf({ inbox: [repoDoc("acme/demo", { workerFloor: "c2/medium" })] });
  const floor = settingsOf(view).find((each) => each.key === "repo:acme/demo:workerFloor")!;
  render(<ChangedSection settings={changedOf(view, stage(EMPTY_DRAFT, floor, null))} onOpen={() => undefined} onUseDefault={() => undefined} />);

  expect(link("repo:acme/demo:workerFloor").querySelector("[data-action=use-default]")).toBeNull();
});

test("the Remote HUD's pair by itself staged back to its default reads off → on and has no Use default left to press", () => {
  const view = viewOf({ gateway: gatewayOf({ pairByItself: false }) });
  const pairByItself = settingsOf(view).find((each) => each.key === "remote.pairByItself")!;
  render(<ChangedSection settings={changedOf(view, stage(EMPTY_DRAFT, pairByItself, null))} onOpen={() => undefined} onUseDefault={() => undefined} />);

  expect(link("remote.pairByItself").querySelector("[data-part=staged-mark]")?.textContent).toBe("off → on");
  expect(link("remote.pairByItself").querySelector("[data-action=use-default]")).toBeNull();
});

test("with nothing changed it says so in one line", () => {
  render(<ChangedSection settings={changedOf(viewOf())} onOpen={() => undefined} onUseDefault={() => undefined} />);

  expect(links()).toEqual([]);
  expect(screen.getByRole("region", { name: "Changed from default" }).textContent).toContain("Every setting is at its default.");
});
