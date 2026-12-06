import { mkdirSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Locator, Page } from "@playwright/test";
import type { GatewayView } from "../src/protocol/generated/GatewayView";
import type { HostView } from "../src/protocol/generated/HostView";
import type { InboxEntry } from "../src/protocol/generated/InboxEntry";
import { LOCAL_HOST } from "../src/transport/localHost";
import { devHook, expect, openSection, openSettings, readFixture, test } from "./support";
import { checkAndSave, hostState, openHud, PAIRED, scrollOn, SERVED, setPairReply, toTop } from "./sweep";

/*
 * Settings' sweep (Settings Task 11, spec §9): every board of the canvas "Jarvis Settings" (its
 * Desktop states at 1440 × 900, its Phone states at 390 × 844 with touch) and the states the spec
 * adds (a failed Apply, the close ask, Undo's "cannot", the empty states), each built through the
 * dev switches and real presses, passing the sweep's checks (`sweep.ts`) and saved as
 * `test-results/settings/<folder>/<board>.png` (ignored): the first screenful under the board's own
 * name, any further one as `<board>-2.png`, `-3`… A judge compares each with its board, so a name
 * is the board's: never renamed. `INDEX.md` beside them says what each shows.
 */

const SHOTS = fileURLToPath(new URL("../test-results/settings/", import.meta.url));

const DESKTOP = { width: 1440, height: 900 };
const PHONE = { width: 390, height: 844 };

/** Every state saved, by `<folder>/<name>`, and what it shows: the index's lines. */
const BOARDS = {
  "desktop/repositories-staged": "Repositories, acme/demo's Setup tab: Reviewers STAGED None, the Highest model (on Models) SET HERE opus, medium (applied before) and STAGED sonnet, high; the bar \"2 changes not applied\".",
  "desktop/changed": "Changed from default: two staged rows (Highest model, Reviewers), the ceiling set here before.",
  "desktop/search": "Search \"merge\": the sections and settings found, as links.",
  "desktop/applied": "After Apply: the bar \"2 changes applied\" with Undo.",
  "desktop/close-ask": "Close with a staged change: \"Discard 1 change?\" with Discard and Keep editing.",
  "desktop/hosts-one-unreachable": "Hosts: under the lead \"1 machine is down: acme-box\" with Show acme-box; This machine (its card opened), Ubuntu (WSL) connected, acme-box (SSH) unreachable with its reason (its card in the second screenful).",
  "desktop/hosts-add-ssh-passed": "Add SSH machine: build-box tested, passed with a warning (no clones found), Add enabled.",
  "desktop/hosts-add-wsl-distro": "Extra: Hosts with a WSL distro offered: Add WSL distro Ubuntu-24.04 beside Re-check all and Add SSH machine.",
  "desktop/hosts-read-only": "The same three hosts as a remote laptop sees them (remote role, 1440 × 900): read only.",
  "desktop/remote-on": "Remote HUD on, served by Tailscale (board 7.4): the address with Copy, the QR code with its line, the code in two groups and its countdown; Phone paired by itself and connected now, a laptop confirmed by you.",
  "desktop/remote-error": "Remote HUD on, its listener failed: the gateway's error banner \"no web root\".",
  "desktop/remote-no-device": "Extra (the brief's empty state): Remote HUD on and served, no device paired.",
  "desktop/remote-off": "Remote HUD off, Tailscale found: TURN ON WITH TAILSCALE, and pair by itself staged on with the bar.",
  "desktop/about": "About: engine, protocol, GitHub ok, agent windows, Updates up to date, data folder and log; no action.",
  "desktop/about-github-limited": "About with GitHub limited (graphql until 10:30): the rail's row needs you.",
  "desktop/quit": "Quit, its own section since the user's look: Restart the engine and Quit Jarvis, under the actions' label.",
  "desktop/repositories-routing": "Repositories, acme/demo's Models tab, every row at its default: Lowest model (haiku, medium) and Highest model (opus, high, its line), screenful by screenful (the rater's rows moved into step 2 in user-flow P4).",
  "desktop/repositories-ceiling-c4": "Highest model staged fable, high: its row states the billing sentence.",
  "desktop/repositories-floor-above": "Highest model staged sonnet, high and Lowest model opus, medium: Apply pressed: the red line \"The floor is above the ceiling: Apply waits until the floor is at or below the ceiling.\" above the Apply bar, which refused it (spec §8.5).",
  "desktop/repositories-remote": "Repositories as a remote laptop sees them (ceiling lowered to sonnet, high at the desktop): the ceiling offers only values at or below it, no Use default on the ceiling.",
  "desktop/empty-no-run": "An empty workspace's Settings (no batch): Limits with no setting row (P3 Ruling R4: back with Task 17).",
  "desktop/empty-no-repository": "The second half of empty-no-run: the start screen's Repositories, its empty line.",
  "phone/repositories-remote": "Repositories as a remote tab sees them (ceiling lowered to sonnet, high at the desktop): the bounds only at or below theirs.",
  "phone/desktop-repositories-ceiling-c4": "A narrow desktop window: Highest model staged fable, high with the billing sentence; the ladder's six steps wrap.",
  "phone/desktop-repositories-floor-above": "A narrow desktop window: the floor above the ceiling staged and Apply pressed: the refusal line under the ceiling's row, clear of the red bar.",
  "phone/sections-clean": "The section list with nothing staged (remote role).",
  "phone/repositories-staged": "Repositories: Reviewers STAGED None, the Highest model SET HERE opus, medium and STAGED sonnet, high; the bar \"2 changes not applied\".",
  "phone/sections-staged": "The section list with Repositories staged, the Apply bar as the sheet's foot.",
  "phone/changed": "Changed from default: two staged rows and one set here.",
  "phone/search": "Search \"merge\": its results under the list's own field, with Back.",
  "phone/close-ask": "Close with a staged change: \"Discard 1 change?\".",
  "phone/hosts-read-only": "Hosts as a remote tab sees them: three hosts, one unreachable, read only (Rescan stays).",
  "phone/remote-read-only": "Remote HUD as a remote tab sees it: on, two devices, read only.",
  "phone/about-remote": "About on a remote tab: the facts, no action.",
  "phone/sign-out-remote": "Sign out, Quit's place on a remote tab: Forget this device's token.",
  "phone/about-forget-ask": "\"Forget this device's token?\" asked.",
  "phone/desktop-hosts-add-wsl-distro": "Extra: a narrow desktop window's Hosts with a WSL distro offered.",
  "phone/desktop-hosts-add-ssh": "A narrow desktop window: Add SSH machine after a passed test (with Back to Hosts).",
  "phone/desktop-remote-pairing": "A narrow desktop window: the Remote HUD served, its QR code, code and countdown.",
  "phone/desktop-sections": "Extra: a narrow desktop window's section list.",
  "phone/desktop-limits": "Extra: a narrow desktop window's Limits.",
  "phone/desktop-repositories": "Extra: a narrow desktop window's Repositories.",
  "phone/desktop-hosts": "Extra: a narrow desktop window's Hosts.",
  "phone/desktop-remote": "Extra: a narrow desktop window's Remote HUD, on with two devices.",
  "phone/desktop-about": "Extra: a narrow desktop window's About.",
  "phone/applied": "A narrow desktop window after Apply: \"1 change applied\", Dismiss beside the heading, Undo under the words.",
  "phone/desktop-quit": "Extra: a narrow desktop window's Quit: Restart the engine and Quit Jarvis.",
  "phone/desktop-changed": "Extra: a narrow desktop window's Changed from default: one row, the Remote HUD's pair by itself set off here.",
  "phone/desktop-search": "Extra: a narrow desktop window's Search \"merge\".",
  "phone/desktop-remote-off": "Extra: Remote HUD off with no Tailscale: D12's line and GET TAILSCALE.",
  "phone/desktop-remote-off-staged": "Extra: Tailscale found, pair by itself staged on, the row's STAGED mark.",
  "phone/desktop-remote-error": "Extra: the gateway's error banner.",
  "phone/desktop-remote-revoke-ask": "Extra: \"Revoke Phone?\" asked, with D18's line: it pairs again by itself.",
  "phone/desktop-hosts-connected": "Extra: the added SSH host connected, its card open.",
  "phone/desktop-hosts-link-lost": "Extra: the SSH host's link lost, its reason under its head.",
  "phone/desktop-hosts-add-ssh-failed": "Extra: Add SSH machine after a failed test (the alias down).",
} as const;

type Board = keyof typeof BOARDS;

const FOLDERS = ["desktop", "phone"] as const;

test.beforeAll(() => {
  for (const folder of FOLDERS) {
    mkdirSync(`${SHOTS}${folder}`, { recursive: true });
  }
});

/**
 * `INDEX.md`, from the boards and the files on disk: every worker writes it whole once its tests
 * end, so the last one to end writes every file this run saved.
 */
test.afterAll(() => {
  const lines = ["# Settings' sweep", "", "Each board of the canvas \"Jarvis Settings\", by folder, from `ui/e2e/settings.spec.ts`.", ""];
  for (const folder of FOLDERS) {
    const files = readdirSync(`${SHOTS}${folder}`);
    lines.push(`## ${folder} (${folder === "desktop" ? "1440 × 900" : "390 × 844, touch"})`, "");
    for (const [board, what] of Object.entries(BOARDS)) {
      const [boardFolder, name] = board.split("/") as [string, string];
      if (boardFolder !== folder) {
        continue;
      }
      const shots = files.filter((file) => new RegExp(`^${name}(-\\d+)?\\.png$`).test(file)).toSorted((a, b) => a.length - b.length || a.localeCompare(b));
      lines.push(`- \`${name}\`: ${what} ${shots.length === 0 ? "(missing)" : `(${shots.join(", ")})`}`);
    }
    lines.push("");
  }
  writeFileSync(`${SHOTS}INDEX.md`, lines.join("\n"));
});

const dialogOf = (page: Page) => page.locator("[data-part=settings-dialog]");
const barOf = (page: Page) => dialogOf(page).locator("[data-part=apply-bar]");

/** Deletes `board`'s shots of an earlier run (`<name>.png`, `<name>-<n>.png`), so the folder holds only this run's. */
function clearShots(board: Board): void {
  const [folder, name] = board.split("/") as [string, string];
  for (const file of readdirSync(`${SHOTS}${folder}`)) {
    if (new RegExp(`^${name}(-\\d+)?\\.png$`).test(file)) {
      rmSync(`${SHOTS}${folder}/${file}`);
    }
  }
}

/**
 * Settings' head (its title or, on the phone, Back and the screen's name, and Close) is in the
 * window: no shot is saved of a sheet scrolled away from it (N1).
 */
async function expectHeadShown(page: Page): Promise<void> {
  const dialog = dialogOf(page);
  if (!(await dialog.isVisible())) {
    return;
  }
  const head = dialog.locator(":scope > div").first();
  await expect(head).toBeInViewport();
  // Settings fills the window on every width (the user's look): its head is the window's top.
  expect((await head.boundingBox())?.y, "the sheet's head is at the top of the window").toBe(0);
  await expect(dialog.locator("[data-action=close-dialog]")).toBeInViewport();
  const back = dialog.locator(":scope > div [data-action^=back-to-]");
  if ((await back.count()) > 0) {
    await expect(back).toBeInViewport();
  }
}

/** Checks and saves the window as it is, as `board` (a question open over Settings, a step). */
async function shoot(page: Page, board: Board): Promise<void> {
  clearShots(board);
  await expectHeadShown(page);
  await checkAndSave(page, board, `${SHOTS}${board}.png`, { view: true });
}

/**
 * Checks and saves Settings one screenful at a time from its top: `board` first, then `board-2`,
 * `-3`… while its main has more below.
 */
async function shootScreenfuls(page: Page, board: Board): Promise<void> {
  const dialog = dialogOf(page);
  clearShots(board);
  let screenful = 1;
  for (let more = await scrollOn(dialog, true); more; more = await scrollOn(dialog, false)) {
    await expectHeadShown(page);
    await checkAndSave(page, `${board}-${screenful}`, `${SHOTS}${board}${screenful === 1 ? "" : `-${screenful}`}.png`, { view: true });
    screenful += 1;
  }
}

/** A host as the fixture's own local host is, under another name, kind and state. */
function hostLike(local: HostView, name: string, kind: HostView["kind"], state: HostView["state"]): HostView {
  return { ...local, name, kind, state, settings: { ...local.settings, cloneRoots: ["/home/reviewer-a/src"] }, cloneRoots: [{ path: "/home/reviewer-a/src", found: true }] };
}

/** Shows the open repository's Models tab (user-flow P1 Task 14, board 3.12): the Workers' rows. */
async function openModels(page: Page): Promise<void> {
  await dialogOf(page).locator("[data-repo-page-tab=models]").click();
  await expect(dialogOf(page).locator("[data-repo-page=models]")).toBeVisible();
}

/** Presses `option` of the rule `setting` on the open repository's tab. */
async function pressRule(page: Page, setting: string, option: string): Promise<void> {
  await dialogOf(page).locator(`[role=radiogroup][data-setting=${setting}]`).getByRole("radio", { name: option }).click();
}

/** The row of the rule `setting` on the open repository's tab. */
function ruleRow(page: Page, setting: string): Locator {
  return dialogOf(page).locator("[role=group]", { has: page.locator(`[data-source-of=${setting}], [role=radiogroup][data-setting=${setting}]`) }).first();
}

/**
 * Builds the staged draft both sizes show (a remote tab's too: it may lower the ceiling and change the reviewers):
 * the Highest model set here (applied first), then the ceiling lowered again and the Reviewers row staged (Limits
 * holds no setting since protocol 9, Ruling R4; the five rules moved into the flows in user-flow P4). Saves
 * Repositories' board on the way, on its Setup tab.
 */
async function stageTwo(page: Page, folder: "desktop" | "phone"): Promise<void> {
  await openSettings(page, "repositories");
  await openModels(page);
  await pressRule(page, "workerCeiling", "opus, medium");
  await barOf(page).locator("[data-action=apply-settings]").click();
  await expect(barOf(page).locator("[data-part=heading]")).toHaveText(/1 change applied/i);
  await expect(dialogOf(page).locator("[data-source-of=workerCeiling]")).toHaveText("set here");

  await pressRule(page, "workerCeiling", "sonnet, high");
  await expect(ruleRow(page, "workerCeiling").locator("[data-part=staged-mark]")).toHaveText(/^STAGED · was/);
  await dialogOf(page).locator("[data-repo-page-tab=setup]").click();
  await dialogOf(page).locator("[role=radiogroup][data-setup-row=reviewers]").getByRole("radio", { name: "None" }).click();
  await expect(barOf(page).locator("[data-part=heading]")).toHaveText(/2 changes not applied/i);
  await shootScreenfuls(page, `${folder}/repositories-staged`);
}

/** Scrolls the row of `setting` to the window and saves it as `board`. */
async function shootRow(page: Page, setting: string, board: Board): Promise<void> {
  await ruleRow(page, setting).scrollIntoViewIfNeeded();
  await shoot(page, board);
}

/** The words a row's hint holds (its notes, and the access's tick), for `setting`. */
const hintOf = (page: Page, setting: string) => ruleRow(page, setting).locator("[data-part=hint]");

/**
 * Rater plan Task 11's Repositories states on a desktop: a ceiling raised to the strongest class with the billing
 * sentence, and a floor above the ceiling, which Settings refuses to Apply. Each discarded after. (The rater's access
 * and model moved into step 2 in user-flow P4: their boards go with them.)
 */
async function shootRouting(page: Page, prefix: "desktop/" | "phone/desktop-"): Promise<void> {
  await openModels(page);
  const risk = "A fable call can bill usage credits without asking, on plans where fable usage does.";
  await pressRule(page, "workerCeiling", "fable, high");
  await expect(hintOf(page, "workerCeiling")).toContainText(risk);
  await shootRow(page, "workerCeiling", `${prefix}repositories-ceiling-c4` as Board);
  await dialogOf(page).locator("[data-action=discard-settings]").click();

  // Spec §8.5: Settings refuses to Apply a floor above the ceiling.
  await pressRule(page, "workerCeiling", "sonnet, high");
  await pressRule(page, "workerFloor", "opus, medium");
  const bounds = dialogOf(page).locator("[data-part=repositories] [data-part=bounds]");
  await expect(bounds).toHaveText("The floor is above the ceiling: Apply waits until the floor is at or below the ceiling.");
  await barOf(page).locator("[data-action=apply-settings]").click();
  await expect(barOf(page).locator("[data-part=reason]")).toContainText("the floor is above the ceiling");
  // The refusal line is in the window, clear of the Apply bar, at every size.
  await bounds.scrollIntoViewIfNeeded();
  const line = (await bounds.boundingBox())!;
  expect(line.y + line.height).toBeLessThanOrEqual((await barOf(page).boundingBox())!.y);
  await shoot(page, `${prefix}repositories-floor-above` as Board);
  await dialogOf(page).locator("[data-action=discard-settings]").click();
}

/**
 * Repositories as a remote tab sees them, the desktop having lowered the ceiling to `c2/high`: no value above the
 * ceiling, no Use default above it.
 */
async function shootRoutingRemote(page: Page, board: Board): Promise<void> {
  const at = "2026-10-30T09:00:00.000Z";
  await devHook(page, "take", [
    { id: `${Date.parse(at)}-repoSettings-acmedemo`, kind: "repoSettings", repo: "acme/demo", workerCeiling: "c2/high", at, doneAt: at, note: null } as InboxEntry,
  ]);
  await openSettings(page, "repositories");
  await openModels(page);
  await expect(dialogOf(page).locator("[role=radiogroup][data-setting=workerCeiling] [role=radio]")).toHaveText([/^(✓ )?haiku, medium$/, /^(✓ )?sonnet, medium$/, /^(✓ )?sonnet, high$/]);
  await expect(ruleRow(page, "workerCeiling").locator("[data-action=use-default]")).toHaveCount(0);
  await shootScreenfuls(page, board);
}

/** Opens Changed from default and saves it, with its staged and set-here rows. */
async function shootChanged(page: Page, board: Board): Promise<void> {
  await openSection(page, "changed");
  const changed = dialogOf(page).getByRole("region", { name: "Changed from default" });
  await expect(changed.locator("[data-part=staged-mark]")).toHaveCount(2);
  await expect(changed).toContainText("Highest model");
  await shootScreenfuls(page, board);
}

/** Types "merge" in the search field and saves the results. */
async function shootSearch(page: Page, board: Board): Promise<void> {
  const back = dialogOf(page).locator("[data-action=back-to-sections]");
  if ((await back.count()) > 0) {
    await back.click();
  }
  await dialogOf(page).locator("[data-part=settings-search]").fill("merge");
  await expect(dialogOf(page).locator("[data-part=search-results]")).toBeVisible();
  // Its count is its heading, seen at every width (M4).
  await expect(dialogOf(page).locator("[data-part=search-results]").getByRole("heading", { name: /settings? match(es)? "merge"/ })).toBeVisible();
  await shootScreenfuls(page, board);
}

/** Stages the Highest model on acme/demo's Models tab, presses Close with the draft still staged and saves the question. */
async function askClose(page: Page, board: Board): Promise<void> {
  await openSettings(page, "repositories");
  await openModels(page);
  await pressRule(page, "workerCeiling", "opus, medium");
  await dialogOf(page).locator("[data-action=close-dialog]").click();
  await expect(page.getByRole("dialog", { name: /^Discard 1 change\?$/ })).toBeVisible();
  await shoot(page, board);
}

test.describe("at 1440 × 900", () => {
  test.use({ viewport: DESKTOP });

  test("staged, Changed, Search and applied", async ({ page }) => {
    await openHud(page, "working", "desktop");
    // acme/demo connected and confirmed, as the engine holds a repository whose Items run: the `repoSetup` doc Apply
    // sends lies over it (the fake reads the stored layer). The fake no longer connects a repository on that doc
    // (P6 Task 1, Ruling P5-R43: it restates no engine rule), so without this the Reviewers change did not settle.
    await devHook(page, "apply", { repos: { "acme/demo": { state: "confirmed", proposal: null, connectedAt: readFixture("working").now } } });
    await stageTwo(page, "desktop");
    // Settings fills the 1440 × 900 window, and the rail's sections fit it: it does not scroll (S11).
    expect(await dialogOf(page).boundingBox()).toEqual({ x: 0, y: 0, width: 1440, height: 900 });
    // The content's 6xl bound (1152px) holds nothing back here: the section takes the main's width less its padding.
    expect(await dialogOf(page).locator(":scope > main").evaluate((main) => main.clientWidth - 40 - main.firstElementChild!.getBoundingClientRect().width)).toBe(0);
    expect(await dialogOf(page).locator(":scope > nav").evaluate((rail) => rail.scrollHeight - rail.clientHeight)).toBeLessThanOrEqual(0);
    await shootChanged(page, "desktop/changed");
    await shootSearch(page, "desktop/search");
    await dialogOf(page).locator("[data-part=settings-search]").fill("");
    await barOf(page).locator("[data-action=apply-settings]").click();
    await expect(barOf(page).locator("[data-part=heading]")).toHaveText(/2 changes applied/i);
    await expect(barOf(page).locator("[data-action=undo-settings]")).toBeVisible();
    await expect(barOf(page).getByRole("button", { name: "Dismiss" })).toBeVisible();
    await shootScreenfuls(page, "desktop/applied");
    // Dismiss hides the bar; the change stays applied.
    await barOf(page).getByRole("button", { name: "Dismiss" }).click();
    await expect(barOf(page)).toHaveCount(0);
    await expect(dialogOf(page).locator("[data-action=open-section][data-section=repositories] [data-part=state]")).toContainText("1 set here");
  });

  test("Close asking first", async ({ page }) => {
    await openHud(page, "working", "desktop");
    await askClose(page, "desktop/close-ask");
  });

  test("Hosts: three, one unreachable, the first open; Add SSH machine after a passed test", async ({ page }) => {
    await openHud(page, "working", "desktop");
    await threeHostsOn(page);
    await openSettings(page, "hosts");
    const hosts = dialogOf(page).locator("[data-part=hosts]");
    await openFirstHost(hosts);
    await expect(hosts.locator("[data-host='acme-box'] [data-part=host-reason]")).toContainText("timed out");
    // What needs the user is said in the first screenful, its link to the card (S-a).
    await expect(hosts.locator("[data-part=hosts-need-you]")).toContainText("1 machine is down: acme-box");
    await expect(hosts.locator("[data-part=hosts-need-you]")).toBeInViewport();
    await shootScreenfuls(page, "desktop/hosts-one-unreachable");
    await hosts.locator("[data-action=open-add-ssh]").click();
    await hosts.getByRole("textbox", { name: "SSH alias" }).fill("build-box");
    await hosts.locator("[data-action=test-ssh]").click();
    await expect(hosts.locator("[data-part=test-verdict]")).toHaveText("Passed with 1 warning: no clones found.");
    await expect(hosts.locator("[data-action=add-ssh]")).toHaveText("Add build-box");
    await expect(hosts.locator("[data-action=test-ssh]")).toHaveText("Test again");
    await expect(hosts.locator("[data-part=test-step][data-step=clones]")).toContainText("no clones found");
    await expect(hosts.locator("[data-action=add-ssh]")).toBeEnabled();
    await shootScreenfuls(page, "desktop/hosts-add-ssh-passed");
  });

  test("Hosts with a WSL distro offered", async ({ page }) => {
    await shootWslOffered(page, "desktop/hosts-add-wsl-distro");
  });

  test("Hosts as a remote laptop sees them", async ({ page }) => {
    await openHud(page, "working", "remote");
    await threeHostsOn(page);
    await openSettings(page, "hosts");
    const hosts = dialogOf(page).locator("[data-part=hosts]");
    await expect(hosts.locator("[data-action=open-add-ssh]")).toHaveCount(0);
    await expectReadOnly(hosts, "Rescan works from here.");
    await openFirstHost(hosts);
    await shootScreenfuls(page, "desktop/hosts-read-only");
  });

  test("Remote HUD: served with its QR code, its error, no device, off with Tailscale found and pair by itself staged", async ({ page }) => {
    await openHud(page, "working", "desktop");
    await setPairReply(page, readFixture("working").now);
    await devHook(page, "setGateway", SERVED);
    await openSettings(page, "remote");
    const section = dialogOf(page).locator("[data-part=gateway]");
    await expect(section.locator('[data-device="Phone"] [data-part=connected-now]')).toBeVisible();
    await expect(section.locator("[data-part=address]")).toHaveText("https://desk.tail-example.invalid");
    await expect(section.getByRole("img", { name: "QR code to pair a phone" })).toBeVisible();
    await expect(section.locator("[data-part=pair-code]")).toHaveText("ABCD 2345");
    await expect(section.locator("[data-part=pair-countdown]")).toContainText("single use");
    await shootScreenfuls(page, "desktop/remote-on");

    await devHook(page, "setGateway", { ...SERVED, listening: false, error: "no web root", devices: SERVED.devices.map((device) => ({ ...device, connected: false })) });
    await expect(section.locator("[data-part=gateway-state][role=alert]")).toHaveText("The Remote HUD cannot start: no web root. Rebuild the app so the HUD's files are beside it.");
    await expect(section.locator("[data-part=connected-now]")).toHaveCount(0);
    await shootScreenfuls(page, "desktop/remote-error");

    await devHook(page, "setGateway", { ...SERVED, devices: [] });
    await expect(section.locator("[data-part=no-devices]")).toBeVisible();
    await shootScreenfuls(page, "desktop/remote-no-device");

    await devHook(page, "setGateway", { ...PAIRED, enabled: false, listening: false, devices: [] });
    await expect(section.getByRole("button", { name: "Turn on with Tailscale" })).toBeVisible();
    await expect(section.getByRole("switch", { name: "Open Jarvis on your phone" })).toHaveAttribute("aria-checked", "false");
    await section.getByRole("switch", { name: "Pair by itself" }).click();
    await expect(section.locator("[data-part=staged-mark]")).toHaveText("STAGED · was off");
    await expect(barOf(page).locator("[data-part=summary]")).toContainText("Pair by itself: off → on");
    await shootScreenfuls(page, "desktop/remote-off");
  });

  test("About, GitHub limited, and Quit", async ({ page }) => {
    await openHud(page, "working", "desktop");
    await openSettings(page, "about");
    const about = dialogOf(page).locator("[data-part=about]");
    await expect(about).toContainText("/home/reviewer-a/.local/share/dev.jarvis.hud");
    // No action: its one button is help's About (issue #6), which reads.
    await expect(about.locator("button:not([data-action=toggle-help])")).toHaveCount(0);
    await shootScreenfuls(page, "desktop/about");
    await devHook(page, "setGithub", { state: "limited", resource: "graphql", until: "2026-10-30T10:30:00.000Z" });
    await expect(about).toContainText("limited: graphql until");
    await shootScreenfuls(page, "desktop/about-github-limited");

    await openSection(page, "quit");
    const quit = dialogOf(page).locator("[data-part=quit-section]");
    await expect(quit.locator("[data-action=restart-engine]")).toBeVisible();
    await expect(quit.locator("[data-part=quit] [data-action=quit]")).toBeVisible();
    await shootScreenfuls(page, "desktop/quit");
  });

  test("Repositories: the Workers' rows, a raised ceiling, a floor above the ceiling", async ({ page }) => {
    await openHud(page, "working", "desktop");
    await openSettings(page, "repositories");
    await openModels(page);
    await expect(dialogOf(page).locator("[role=radiogroup][data-setting=workerCeiling] [role=radio]")).toHaveText([/^(✓ )?haiku, medium$/, /^(✓ )?sonnet, medium$/, /^(✓ )?sonnet, high$/, /^(✓ )?opus, medium$/, /^(✓ )?opus, high$/, /^(✓ )?fable, high$/]);
    await expect(hintOf(page, "workerCeiling")).toContainText("No session runs above this. Raise it here to go higher.");
    await shootScreenfuls(page, "desktop/repositories-routing");
    await shootRouting(page, "desktop/");
  });

  test("Repositories as a remote laptop sees them", async ({ page }) => {
    await openHud(page, "working", "remote");
    await shootRoutingRemote(page, "desktop/repositories-remote");
  });

  test("an empty workspace's Settings: no batch, no repository", async ({ page }) => {
    await openHud(page, "empty", "desktop");
    await openSettings(page, "limits");
    // Board 5.16 (P3 Task 17; bounded resources Task 10): this machine's agents, builds and model calls at once,
    // the meters unknown with no usage read, nothing held.
    const steppers = dialogOf(page).locator("[data-part=limits] [role=spinbutton]");
    await expect(steppers).toHaveCount(3);
    for (const name of ["agents at once", "builds at once", "model calls at once"]) {
      await expect(dialogOf(page).locator("[data-part=limits]").getByRole("spinbutton", { name })).toHaveCount(1);
    }
    await expect(dialogOf(page).locator("[data-part=limits] [role=meter]").first()).toHaveAttribute("aria-valuetext", "unknown");
    await expect(dialogOf(page).locator("[data-part=holds-now]")).toContainText("Nothing holds work now.");
    await expect(dialogOf(page).locator("[data-part=run-cap]")).toHaveCount(0);
    await shootScreenfuls(page, "desktop/empty-no-run");
    await openSection(page, "repositories");
    await expect(dialogOf(page).locator("[data-part=repositories]")).toContainText(/no repository yet/i);
    await expect(dialogOf(page).locator("[data-part=repositories]")).not.toContainText("next poll");
    await shootScreenfuls(page, "desktop/empty-no-repository");
  });
});

/** Gives the fake engine three hosts (`__jarvisDev.setHosts`): its own, a WSL distro, and an SSH host whose link timed out. */
async function threeHostsOn(page: Page): Promise<void> {
  const local = LOCAL_HOST;
  const hosts: HostView[] = [
    local,
    hostLike(local, "Ubuntu", { type: "wsl", distro: "Ubuntu" }, { type: "ok" }),
    hostLike(local, "acme-box", { type: "ssh", alias: "acme-box" }, { type: "unreachable", since: "2026-10-30T09:58:00Z", reason: "ssh: connect to host acme-box port 22: Connection timed out" }),
  ];
  await devHook(page, "setHosts", hosts);
}

/** Hosts on the desktop with a WSL distro the engine found (`setHostCandidates`): Add WSL distro offered. */
async function shootWslOffered(page: Page, board: Board): Promise<void> {
  await openHud(page, "working", "desktop");
  await devHook(page, "setHostCandidates", [{ distro: "Ubuntu-24.04", hasClaude: true }]);
  await openSettings(page, "hosts");
  await expect(dialogOf(page).locator("[data-part=hosts] [data-action=add-distro]")).toHaveText("Add WSL distro Ubuntu-24.04");
  await shootScreenfuls(page, board);
}

/** A section a remote tab only reads: its tag, and its own reason ending as `ends`. */
async function expectReadOnly(section: Locator, ends: string): Promise<void> {
  await expect(section.locator("[data-part=read-only-tag]")).toHaveText(/read only · changed at the desktop/i);
  await expect(section.locator("[data-part=read-only]")).toContainText(ends);
}

/** Opens the first host's card, unless it shows open already. */
async function openFirstHost(hosts: Locator): Promise<void> {
  const toggle = hosts.locator("[data-host] [data-action=toggle-host]").first();
  if ((await toggle.getAttribute("aria-expanded")) !== "true") {
    await toggle.click();
  }
  await expect(toggle).toHaveAttribute("aria-expanded", "true");
}

test.describe("at 390 × 844 with touch, as a remote tab", () => {
  test.use({ viewport: PHONE, hasTouch: true, isMobile: true });

  test("the list clean and staged, Repositories staged, Changed and Search", async ({ page }) => {
    await openHud(page, "working", "remote");
    await page.getByTestId("settings").click();
    await expect(dialogOf(page).locator("[data-part=settings-nav]")).toBeVisible();
    await expect(barOf(page)).toHaveCount(0);
    await shootScreenfuls(page, "phone/sections-clean");
    await dialogOf(page).locator("[data-action=close-dialog]").click();

    await stageTwo(page, "phone");
    await dialogOf(page).locator("[data-action=back-to-sections]").click();
    for (const section of ["repositories"]) {
      await expect(dialogOf(page).locator(`[data-action=open-section][data-section=${section}] [data-part=tag]`)).toContainText(/staged/i);
    }
    await shootScreenfuls(page, "phone/sections-staged");
    await shootChanged(page, "phone/changed");
    await shootSearch(page, "phone/search");
  });

  test("Close asking first", async ({ page }) => {
    await openHud(page, "working", "remote");
    await askClose(page, "phone/close-ask");
  });

  test("Repositories: the bounds lowered only", async ({ page }) => {
    await openHud(page, "working", "remote");
    await shootRoutingRemote(page, "phone/repositories-remote");
  });

  test("Hosts and Remote HUD read only", async ({ page }) => {
    await openHud(page, "working", "remote");
    await threeHostsOn(page);
    await devHook(page, "setGateway", PAIRED);
    await openSettings(page, "hosts");
    const hosts = dialogOf(page).locator("[data-part=hosts]");
    await expect(hosts.locator("[data-action=open-add-ssh]")).toHaveCount(0);
    await expectReadOnly(hosts, "Rescan works from here.");
    await openFirstHost(hosts);
    await shootScreenfuls(page, "phone/hosts-read-only");

    await openSection(page, "remote");
    await expect(dialogOf(page).locator("[data-part=gateway] [data-action=open-pair]")).toHaveCount(0);
    await expectReadOnly(dialogOf(page).locator("[data-part=gateway]"), "a lost device cannot pair another.");
    await shootScreenfuls(page, "phone/remote-read-only");
  });

  test("About with no action, and Sign out's Forget asked", async ({ page }) => {
    await openHud(page, "working", "remote");
    await openSettings(page, "about");
    const about = dialogOf(page).locator("[data-part=about]");
    // No action: its one button is help's About (issue #6), which reads.
    await expect(about.locator("button:not([data-action=toggle-help])")).toHaveCount(0);
    await shootScreenfuls(page, "phone/about-remote");

    await openSection(page, "quit");
    const signOut = dialogOf(page).locator("[data-part=quit-section]");
    await expect(signOut.locator("[data-action=restart-engine]")).toHaveCount(0);
    await expect(signOut.locator("[data-action=forget-device]")).toBeVisible();
    await shootScreenfuls(page, "phone/sign-out-remote");
    await signOut.locator("[data-action=forget-device]").click();
    await expect(page.getByRole("dialog", { name: "Forget this device's token?" })).toBeVisible();
    await shoot(page, "phone/about-forget-ask");
  });
});

test.describe("at 390 × 844 with touch, a narrow desktop window", () => {
  test.use({ viewport: PHONE, hasTouch: true, isMobile: true });

  test("the list and every section, screenful by screenful", async ({ page }) => {
    await openHud(page, "working", "desktop");
    await devHook(page, "setGateway", PAIRED);
    await page.getByTestId("settings").click();
    await expect(dialogOf(page).locator("[data-part=settings-nav]")).toBeVisible();
    await shootScreenfuls(page, "phone/desktop-sections");
    const boards = {
      limits: "phone/desktop-limits",
      repositories: "phone/desktop-repositories",
      hosts: "phone/desktop-hosts",
      remote: "phone/desktop-remote",
      about: "phone/desktop-about",
      quit: "phone/desktop-quit",
      changed: "phone/desktop-changed",
    } as const;
    for (const [section, board] of Object.entries(boards)) {
      await openSection(page, section as keyof typeof boards);
      await expect(dialogOf(page).locator("[data-action=back-to-sections]")).toBeVisible();
      if (section === "changed") {
        // What its index line says: one row, the Remote HUD's pair by itself the paired gateway set off.
        await expect(dialogOf(page).locator("[data-setting-link]")).toHaveCount(1);
        await expect(dialogOf(page).locator("[data-setting-link='remote.pairByItself']")).toBeVisible();
      }
      await shootScreenfuls(page, board);
    }
    await shootSearch(page, "phone/desktop-search");
  });

  test("Hosts with a WSL distro offered", async ({ page }) => {
    await shootWslOffered(page, "phone/desktop-hosts-add-wsl-distro");
  });

  test("Repositories: a raised ceiling, a floor above the ceiling", async ({ page }) => {
    await openHud(page, "working", "desktop");
    await openSettings(page, "repositories");
    await shootRouting(page, "phone/desktop-");
  });

  test("applied: the bar's Dismiss beside its heading, Undo under the words; Dismiss hides the bar", async ({ page }) => {
    await openHud(page, "working", "desktop");
    await openSettings(page, "repositories");
    await openModels(page);
    await pressRule(page, "workerCeiling", "opus, medium");
    await barOf(page).locator("[data-action=apply-settings]").click();
    await expect(barOf(page).locator("[data-part=heading]")).toHaveText(/1 change applied/i);
    const dismiss = barOf(page).getByRole("button", { name: "Dismiss" });
    await expect(dismiss).toBeVisible();
    await shootScreenfuls(page, "phone/applied");
    await dismiss.click();
    await expect(barOf(page)).toHaveCount(0);
  });

  test("Remote HUD: off with no Tailscale, Tailscale found with pair by itself staged, its error, served with its QR code, and Revoke asked", async ({ page }) => {
    await openHud(page, "working", "desktop");
    await setPairReply(page, readFixture("working").now);
    const missing: GatewayView = { ...PAIRED, enabled: false, listening: false, tailscale: { ...PAIRED.tailscale, state: { kind: "missing" }, dnsName: null, login: null } };
    await devHook(page, "setGateway", missing);
    await openSettings(page, "remote");
    const dialog = dialogOf(page);
    const section = dialog.locator("[data-part=gateway]");
    // Off with no Tailscale: D12's line and GET TAILSCALE, the devices kept.
    await expect(section.getByRole("link", { name: "Get Tailscale" })).toHaveAttribute("href", "https://tailscale.com/download");
    await expect(section.getByRole("switch", { name: "Open Jarvis on your phone" })).toBeDisabled();
    await shootScreenfuls(page, "phone/desktop-remote-off");
    // Tailscale found; pair by itself staged, not applied: the row says so, and the Apply bar shows.
    await devHook(page, "setGateway", { ...PAIRED, enabled: false, listening: false });
    await expect(section.getByRole("button", { name: "Turn on with Tailscale" })).toBeVisible();
    await section.getByRole("switch", { name: "Pair by itself" }).click();
    await expect(section.locator("[data-part=staged-mark]")).toHaveText("STAGED · was off");
    await toTop(section);
    await shoot(page, "phone/desktop-remote-off-staged");
    await dialog.locator("[data-action=discard-settings]").click();
    // On, but the listener failed: the section's banner.
    await devHook(page, "setGateway", { ...PAIRED, listening: false, error: "no web root", devices: PAIRED.devices.map((device) => ({ ...device, connected: false })) });
    await expect(section.locator("[data-part=gateway-state][role=alert]")).toContainText("no web root");
    await toTop(section);
    await shoot(page, "phone/desktop-remote-error");
    // Served: the address, the QR code, the code and its countdown; a device connected now.
    await devHook(page, "setGateway", SERVED);
    await expect(section.locator('[data-device="Phone"] [data-part=connected-now]')).toBeVisible();
    await expect(section.locator("[data-part=pair-code]")).toHaveText("ABCD 2345");
    await expect(section.locator("[data-part=pair-countdown]")).toContainText("single use");
    await shootScreenfuls(page, "phone/desktop-remote-pairing");
    // Pair by itself on: REVOKE of the phone, which paired by itself, says it pairs again (D18).
    await devHook(page, "setGateway", { ...SERVED, pairByItself: true });
    await section.getByRole("button", { name: "Revoke Phone" }).click();
    const ask = page.getByRole("dialog", { name: "Revoke Phone?" });
    await expect(ask).toBeVisible();
    await expect(ask.locator("[data-part=confirm-detail]")).toContainText("pairs again by itself");
    await shoot(page, "phone/desktop-remote-revoke-ask");
  });

  test("Hosts: Add SSH machine after a passed test, the host connected, its link lost, and a failed test", async ({ page }) => {
    await openHud(page, "working", "desktop");
    await openSettings(page, "hosts");
    const hosts = dialogOf(page).locator("[data-part=hosts]");
    const alias = hosts.getByRole("textbox", { name: "SSH alias" });
    // Add SSH machine is a screen of its own on the phone: Back, its heading, the step; no card.
    await hosts.locator("[data-action=open-add-ssh]").click();
    await expect(dialogOf(page).locator(":scope > div [data-action=back-to-hosts]")).toBeVisible();
    await expect(hosts.locator("[data-host]")).toHaveCount(0);
    await alias.fill("acme-box");
    await hosts.locator("[data-action=test-ssh]").click();
    await expect(hosts.locator("[data-part=test-verdict]")).toHaveText(/^Passed/);
    await shootScreenfuls(page, "phone/desktop-hosts-add-ssh");
    await hosts.locator("[data-action=add-ssh]").click();
    const row = hosts.locator("[data-host='acme-box']");
    await expect(row).toBeVisible();
    await hostState(page, "acme-box", { type: "ok" });
    await row.locator("[data-action=toggle-host]").click();
    await expect(row.locator("[data-action=toggle-host]")).toHaveAttribute("aria-expanded", "true");
    await toTop(row);
    await shoot(page, "phone/desktop-hosts-connected");
    await hostState(page, "acme-box", { type: "unreachable", since: "2026-10-30T09:58:00Z", reason: "ssh: connect to host acme-box port 22: Connection timed out" });
    await expect(row.locator("[data-part=host-reason]")).toContainText("timed out");
    await toTop(row);
    await shoot(page, "phone/desktop-hosts-link-lost");
    await hosts.locator("[data-action=open-add-ssh]").click();
    await alias.fill("down");
    await hosts.locator("[data-action=test-ssh]").click();
    await expect(hosts.locator("[data-part=test-verdict]")).toHaveText("The test of down did not pass.");
    await toTop(hosts.locator("[data-part=add-ssh]"));
    await shoot(page, "phone/desktop-hosts-add-ssh-failed");
  });
});
