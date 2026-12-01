import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { page, userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import { inboxId } from "../model/inboxDocs";
import { inboxRepoSettings } from "../model/repoSettings";
import { settingElementId } from "../model/settings/rows";
import { repoDoc } from "../model/settings/test-support";
import type { GatewayView } from "../protocol/generated/GatewayView";
import { PROTOCOL_VERSION } from "../protocol/version";
import { FIXTURE_ENGINE_VERSION } from "../transport/fixture";
import { DESKTOP_WINDOW, FIXED_NOW, mountApp, openSection, openSettings, PHONE_WINDOW, resizeWindow, SAMPLES, seeded, settingsDialog as dialog, unmountAll } from "./test-support";

const VIEWPORT = [window.innerWidth, window.innerHeight] as const;

afterEach(async () => {
  unmountAll();
  await page.viewport(...VIEWPORT);
});

/** The base store: item 101 with its open choice question. */
const SEED = seeded({ items: { "acme-demo-101": SAMPLES.item }, questions: { "acme-demo-101-1": SAMPLES.choice } });

/** A gateway that is on but could not listen: the Remote HUD section needs the user. */
const GATEWAY_FAILED: GatewayView = { enabled: true, port: 18765, listening: false, error: "no web root", pairByItself: true, devicesChangeWhatRuns: false, changes: [], channel: "loopback", tailscale: { state: { kind: "missing" }, dnsName: null, login: null, tagged: false, serve: { kind: "off" } }, asks: [], devices: [] };

/** A listening gateway with one paired device. */
const GATEWAY_PAIRED: GatewayView = {
  enabled: true,
  port: 18765,
  listening: true,
  error: null,
  pairByItself: true, devicesChangeWhatRuns: false, changes: [],
  channel: "socket",
  tailscale: { state: { kind: "missing" }, dnsName: null, login: null, tagged: false, serve: { kind: "off" } },
  asks: [],
  devices: [{ id: "a1b2c3d4e5f60718", name: "Phone", pairedBy: "code", pairedAt: "2026-10-28T09:00:00Z", lastSeenAt: "2026-10-28T09:40:00Z", connected: false }],
};

const row = (id: string) => dialog().querySelector<HTMLButtonElement>(`[data-action=open-section][data-section=${id}]`)!;
const rowIds = () => [...dialog().querySelectorAll<HTMLElement>("[data-action=open-section]:not([data-section=changed])")].map((each) => each.dataset["section"]);
const stateOf = (id: string) => row(id).querySelector("[data-part=state]")!.textContent;
const main = () => dialog().querySelector<HTMLElement>(":scope > main")!;
/** The sections the dialog shows now, by their root's part. */
const shownSections = () => [...main().querySelectorAll<HTMLElement>("section[aria-labelledby]")].map((section) => section.dataset["part"]);

describe("the shell of Settings", () => {

  test("it opens on Limits with its title focused, and a row opens its section: only that one is in the page", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings();

    const opened = { focused: document.activeElement === within(dialog()).getByRole("heading", { name: "Settings" }), shown: shownSections() };
    await userEvent.click(row("hosts"));

    expect(opened).toEqual({ focused: true, shown: ["limits"] });
    expect(shownSections()).toEqual(["hosts"]);
    expect(row("hosts").getAttribute("aria-current")).toBe("true");
    expect(row("limits").hasAttribute("aria-current")).toBe(false);
    // The rail stays beside it, and the pressed row keeps the focus.
    expect(document.activeElement).toBe(row("hosts"));
    expect(screen.getByRole("region", { name: "Machines" }).querySelector('[data-host="This machine"]')).not.toBeNull();
  });

  test("each section opens its own part: Repositories, the Remote HUD's gateway, About and the desktop's Quit", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings();

    const parts: (string | undefined)[][] = [];
    for (const id of ["repositories", "remote", "about", "quit"]) {
      await userEvent.click(row(id));
      parts.push(shownSections());
    }

    expect(parts).toEqual([["repositories"], ["gateway"], ["about"], ["quit-section"]]);
  });

  test("the first section is the one that needs you", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: SEED, gateway: GATEWAY_FAILED });
    await openSettings();

    expect(row("remote").querySelector("[data-part=tag]")!.textContent).toBe(" · needs you");
    expect(shownSections()).toEqual(["gateway"]);
    expect(row("remote").getAttribute("aria-current")).toBe("true");
  });

  test("with no batch yet Limits shows each machine's agents and the rules, and nothing throws (Review Focus 4)", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    const app = mountApp({ fixture: seeded({ batch: null }) });
    await openSettings();

    expect(app.store.getSnapshot().snapshot?.state.workspace.batches).toEqual({});
    expect(stateOf("limits")).toBe("2 agents at once");
    expect(stateOf("repositories")).toBe("no repository yet");
    expect(shownSections()).toEqual(["limits"]);
    // Board 5.16: this machine's agents at once, and no cap of before.
    expect(within(dialog()).getByRole("spinbutton", { name: "Agents at once on This machine" })).toBeTruthy();
    expect(dialog().querySelector("[data-part=run-cap]")).toBeNull();
  });

  test("Changed from default holds its count, and with nothing changed its pane says so", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings();

    await userEvent.click(row("changed"));

    expect(row("changed").querySelector("[data-part=count]")!.textContent).toBe("0");
    expect(row("changed").getAttribute("aria-current")).toBe("true");
    expect(within(main()).getByRole("region", { name: "Changed from default" }).textContent).toContain("Every setting is at its default.");
  });

  test("Close, named so, closes it and gives the focus back to Settings; so does Escape", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings();
    const close = within(dialog()).getByRole("button", { name: "Close" });

    await userEvent.click(close);
    const closed = { open: dialog().open, focus: document.activeElement === screen.getByTestId("settings") };
    await openSettings("hosts");
    await userEvent.keyboard("{Escape}");

    expect([close.dataset["action"], close.dataset["dialog"]]).toEqual(["close-dialog", "settings-dialog"]);
    expect(closed).toEqual({ open: false, focus: true });
    expect(dialog().open).toBe(false);
    expect(document.activeElement).toBe(screen.getByTestId("settings"));
  });

  test("a section opened from the rail shows from its top, not where the last one was scrolled", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: "working" });
    await openSettings("repositories");
    main().scrollTop = main().scrollHeight;
    const scrolled = main().scrollTop;

    await userEvent.click(row("hosts"));

    expect(scrolled).toBeGreaterThan(0);
    expect(main().scrollTop).toBe(0);
  });

  test("each open starts at the first section again, not the one left open", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings("hosts");
    await userEvent.keyboard("{Escape}");

    await openSettings();

    expect(shownSections()).toEqual(["limits"]);
  });
});

describe("the shell on a phone", () => {
  test("it opens on the list with its heading focused; a row opens its section with Back, and the focus goes to its heading", async () => {
    await page.viewport(...PHONE_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings();

    const opened = {
      focused: document.activeElement === within(dialog()).getByRole("heading", { name: "Settings" }),
      list: main().querySelector("[data-part=settings-nav]") !== null,
      rows: rowIds(),
      shown: shownSections(),
    };
    await userEvent.click(row("hosts"));

    expect(opened).toEqual({ focused: true, list: true, rows: ["hosts", "repositories", "myDefaults", "limits", "remote", "about", "quit"], shown: [] });
    expect(shownSections()).toEqual(["hosts"]);
    expect(dialog().querySelector("[data-part=settings-nav]")).toBeNull();
    // Back and the section's name are the dialog's fixed head bar (M4): nothing above it, no second title row, never scrolled away.
    const head = dialog().querySelector<HTMLElement>(":scope > div")!;
    expect(document.activeElement).toBe(within(head).getByRole("heading", { name: "Machines" }));
    expect(head.querySelector("[data-action=back-to-sections]")).not.toBeNull();
    expect(within(head).getByRole("heading", { name: "Settings" }).getBoundingClientRect().width).toBeLessThanOrEqual(1);
    expect(main().querySelector("[data-action=back-to-sections]")).toBeNull();
  });

  test("Back returns to the list with the focus on the row it came from", async () => {
    await page.viewport(...PHONE_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings("hosts");

    await userEvent.click(dialog().querySelector<HTMLElement>("[data-action=back-to-sections]")!);

    expect(shownSections()).toEqual([]);
    expect(main().querySelector("[data-part=settings-nav]")).not.toBeNull();
    expect(document.activeElement).toBe(row("hosts"));
  });

  test("Escape on a section goes back to the list first, and on the list it closes", async () => {
    await page.viewport(...PHONE_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings("remote");

    await userEvent.keyboard("{Escape}");
    const back = { open: dialog().open, shown: shownSections(), focus: document.activeElement === row("remote") };
    await userEvent.keyboard("{Escape}");

    expect(back).toEqual({ open: true, shown: [], focus: true });
    expect(dialog().open).toBe(false);
    expect(document.activeElement).toBe(screen.getByTestId("settings"));
  });

  test("each open starts on the list again", async () => {
    await page.viewport(...PHONE_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings("hosts");
    await userEvent.click(within(dialog()).getByRole("button", { name: "Close" }));

    await openSettings();

    expect(shownSections()).toEqual([]);
    expect(main().querySelector("[data-part=settings-nav]")).not.toBeNull();
  });
});

describe("the APP group's sections by role", () => {
  test("the desktop's Quit section quits the app through the shell, as the tray's Quit does (Ruling RB-24)", async () => {
    const app = mountApp({ fixture: SEED });
    await openSettings("quit");

    await userEvent.click(within(dialog().querySelector<HTMLElement>("[data-part=quit-section] [data-part=quit]")!).getByRole("button", { name: "Quit" }));

    expect(app.shellFake.calls.quit).toBe(1);
  });

  test("the desktop's Quit section restarts the engine through the shell, and reads Restarting… until the new engine is ready, past a switch of section", async () => {
    const app = mountApp({ fixture: SEED });
    await openSettings("quit");
    const restart = () => dialog().querySelector<HTMLElement>("[data-part=quit-section] [data-action=restart-engine]")!;

    await userEvent.click(restart());
    // The shell answered at once, as `engine_restart` does: the engine has not come back yet.
    const pressed = restart().textContent;
    act(() => app.transport.emitStatus({ state: "restarting", message: "restarting the engine", stderrTail: [] }));
    await openSection("limits");
    await openSection("quit");
    const afterSwitch = restart().textContent;
    act(() => {
      app.transport.restart();
      app.transport.emitStatus({ state: "ready", message: null, stderrTail: [] });
    });

    expect(app.shellFake.calls.restart).toBe(1);
    expect([pressed, afterSwitch]).toEqual(["Restarting…", "Restarting…"]);
    await waitFor(() => expect(restart().textContent).toBe("Restart engine"));
  });

  test("a remote tab's are About, the engine's version and protocol, and Sign out: no Quit, and Forget signs the tab out once asked", async () => {
    let forgot = 0;
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: SEED, role: "remote", onForget: () => (forgot += 1) });
    await openSettings();

    const labels = [row("about"), row("quit")].map((each) => each.querySelector("[data-part=label]")!.textContent);
    await userEvent.click(row("about"));
    const about = dialog().querySelector<HTMLElement>("[data-part=about]")!;
    const facts = [within(about).queryByText(`v${FIXTURE_ENGINE_VERSION}`) !== null, within(about).queryByText(String(PROTOCOL_VERSION)) !== null, about.querySelector("button:not([data-action=toggle-help])")];
    await userEvent.click(row("quit"));
    const signOut = dialog().querySelector<HTMLElement>("[data-part=quit-section]")!;

    expect(labels).toEqual(["About", "Sign out"]);
    expect(facts).toEqual([true, true, null]);
    expect(dialog().querySelector("[data-part=quit]")).toBeNull();
    expect(dialog().querySelector("[data-action=restart-engine]")).toBeNull();
    await userEvent.click(signOut.querySelector<HTMLElement>("[data-action=forget-device]")!);
    await userEvent.click(within(screen.getByRole("dialog", { name: "Forget this device's token?" })).getByRole("button", { name: "Forget" }));
    expect(forgot).toBe(1);
  });

  test("a remote tab sees Hosts read-only and Repositories as it is: the engine takes repoSettings from anywhere", async () => {
    mountApp({ fixture: "working", role: "remote" });
    await openSettings();
    const tag = row("hosts").querySelector("[data-part=tag]")?.textContent;
    await userEvent.click(row("hosts"));
    const hostsReadOnly = dialog().querySelector("[data-part=hosts] [data-part=read-only]") !== null;
    await userEvent.click(dialog().querySelector<HTMLElement>("[data-action=back-to-sections]")!);
    await userEvent.click(row("repositories"));

    const radios = [...dialog().querySelectorAll<HTMLButtonElement>("[data-part=repositories] [role=radio]")];
    expect([tag, hostsReadOnly]).toEqual([" · read only", true]);
    expect(radios.length).toBeGreaterThan(0);
    expect(radios.filter((radio) => radio.disabled || radio.title !== "")).toEqual([]);
    expect(dialog().querySelector("[data-part=repositories] [data-part=read-only]")).toBeNull();
  });
});

describe("a section that left the page", () => {
  test("a refused QA address whose reply lands after another section opened shows in the HUD's notice", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    const app = mountApp({ fixture: SEED, failNext: "invalid" });
    await openSettings("hosts");
    await userEvent.type(within(dialog()).getByRole("textbox", { name: "QA address of This machine" }), "qa-box");
    const release = app.transport.hold();

    // The press blurs the field, which sends; the section is gone before the reply lands.
    await userEvent.click(row("limits"));
    expect(app.transport.sent.at(-1)?.type).toBe("hosts.set");
    await act(async () => release());

    await waitFor(() => expect(screen.getByTestId("banner").textContent).toBe("Hosts not sent: injected failure"));
  });

  test("a QR code whose reply lands after another section opened shows on return, and is not asked again", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    const served: GatewayView = { ...GATEWAY_PAIRED, tailscale: { ...GATEWAY_PAIRED.tailscale, state: { kind: "running" }, serve: { kind: "on", url: "https://desk.tail-example.invalid" } } };
    const app = mountApp({ fixture: SEED, gateway: served });
    app.transport.setReply("gateway.pair", { ok: true, result: { code: "ABCD2345", expiresAt: new Date(app.clock.now() + 10 * 60_000).toISOString(), url: "https://desk.tail-example.invalid/#pair=ABCD2345" } });
    const release = app.transport.hold();
    await openSettings("remote");

    await userEvent.click(row("limits"));
    await act(async () => release());
    await userEvent.click(row("remote"));

    // The section shows again, holding the code.
    await waitFor(() => expect(dialog().querySelector("[data-part=pair-code]")?.textContent).toBe("ABCD 2345"));
    expect(app.transport.sent.filter((request) => request.type === "gateway.pair")).toHaveLength(1);
  });
});

describe("what stays put", () => {
  test("the section shown does not move when a section turns red while Settings is open, nor after the window widens from the list", async () => {
    await page.viewport(...PHONE_WINDOW);
    const app = mountApp({ fixture: SEED });
    await openSettings();
    await resizeWindow(DESKTOP_WINDOW);
    const widened = shownSections();

    act(() => app.transport.setGateway(GATEWAY_FAILED));
    await waitFor(() => expect(row("remote").querySelector("[data-part=tag]")?.textContent).toBe(" · needs you"));

    expect(widened).toEqual(["limits"]);
    expect(shownSections()).toEqual(["limits"]);
  });

  test("on a phone, Escape on a section's question closes the question alone: the section stays", async () => {
    await page.viewport(...PHONE_WINDOW);
    mountApp({ fixture: SEED, gateway: GATEWAY_PAIRED });
    await openSettings("remote");
    await userEvent.click(within(dialog()).getByRole("button", { name: "Revoke Phone" }));
    const asked = screen.getByRole("dialog", { name: "Revoke Phone?" }) as HTMLDialogElement;

    await userEvent.keyboard("{Escape}");

    expect([asked.open, dialog().open, shownSections()]).toEqual([false, true, ["gateway"]]);
    expect(dialog().querySelector("[data-action=back-to-sections]")).not.toBeNull();
  });

  test("Escape and Close give the focus back to Settings even when its press did not focus it (macOS WebKit)", async () => {
    mountApp({ fixture: SEED });
    const settings = await screen.findByTestId("settings");
    async function openWithFocusElsewhere() {
      screen.getByTestId("sound").focus();
      fireEvent.click(settings);
      await waitFor(() => expect(dialog().open).toBe(true));
    }

    await openWithFocusElsewhere();
    await userEvent.keyboard("{Escape}");
    expect([dialog().open, document.activeElement]).toEqual([false, settings]);

    await openWithFocusElsewhere();
    await userEvent.click(within(dialog()).getByRole("button", { name: "Close" }));
    expect([dialog().open, document.activeElement]).toEqual([false, settings]);
  });
});

describe("staged changes and the Apply bar", () => {
  const bar = () => dialog().querySelector<HTMLElement>("[data-part=apply-bar]");
  const barButton = (action: string) => bar()!.querySelector<HTMLElement>(`[data-action=${action}]`)!;
  // Protocol 9 took the agents' stepper out of Limits (Ruling R4), and P4 the five rules out of Repositories: the bar's
  // vehicle is acme/demo's Lowest model, on its Models tab.
  const floor = () => dialog().querySelector<HTMLElement>("[data-setting=workerFloor]")!;
  /** The Lowest model checked now, by its words (its tab shown or not). */
  const chosen = () => [...floor().querySelectorAll<HTMLElement>("[role=radio]")].find((radio) => radio.getAttribute("aria-checked") === "true")?.textContent?.replace(/^✓ /, "");
  /** Shows the repository's Models tab, where the floor and the ceiling are. */
  const showModels = () => userEvent.click(within(dialog()).getByRole("tab", { name: "Models" }));
  const stepUp = async () => {
    await showModels();
    await userEvent.click(within(floor()).getByRole("radio", { name: "sonnet, medium" }));
  };
  /** Stages acme/demo's Highest model one step down, on its Models tab. */
  const ceilingDown = async () => {
    await showModels();
    await userEvent.click(within(dialog().querySelector<HTMLElement>("[data-setting=workerCeiling]")!).getByRole("radio", { name: "sonnet, high" }));
  };
  const discardAsk = () => screen.queryByRole("dialog", { name: /^Discard \d+ changes?\?$/ }) as HTMLDialogElement | null;
  /** Another device sets acme/demo's Lowest model here to its default's value, as a `repoSettings` doc. */
  const otherDevice = () => inboxRepoSettings("acme/demo", { workerFloor: "c1/medium" }, FIXED_NOW - 1);
  const sentKinds = (app: ReturnType<typeof mountApp>) =>
    app.transport.sent.flatMap((request) => (request.type === "inbox.add" ? [request.doc.kind] : request.type === "gateway.set" ? ["gateway.set"] : []));

  test("Close with a staged change asks Discard 1 change?; Keep editing keeps the draft and the dialog", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings("repositories");
    await stepUp();

    await userEvent.click(within(dialog()).getByRole("button", { name: "Close" }));
    const asked = discardAsk();
    const askedOpen = asked?.open;
    await userEvent.click(within(asked!).getByRole("button", { name: "Keep editing" }));

    expect(askedOpen).toBe(true);
    expect([discardAsk(), dialog().open, chosen()]).toEqual([null, true, "sonnet, medium"]);
    expect(bar()?.querySelector("[data-part=heading]")?.textContent).toBe("1 change not applied");
  });

  test("Escape inside the ask is Keep editing", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings("repositories");
    await stepUp();
    await userEvent.click(within(dialog()).getByRole("button", { name: "Close" }));

    await userEvent.keyboard("{Escape}");

    expect([discardAsk(), dialog().open, chosen()]).toEqual([null, true, "sonnet, medium"]);
    expect(bar()?.querySelector("[data-part=heading]")?.textContent).toBe("1 change not applied");
  });

  test("Escape on Quit's question closes only it: no Discard question, no quit, and the draft stays", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    const app = mountApp({ fixture: SEED });
    await openSettings("repositories");
    await stepUp();
    await openSection("quit");
    await userEvent.click(within(dialog().querySelector<HTMLElement>("[data-part=quit-section] [data-part=quit]")!).getByRole("button", { name: "Quit" }));
    const quitAsk = document.querySelector<HTMLDialogElement>("[data-part=quit-staged-dialog]")!;
    const askedOpen = quitAsk.open;

    await userEvent.keyboard("{Escape}");

    expect([askedOpen, quitAsk.open, discardAsk(), dialog().open, app.shellFake.calls.quit]).toEqual([true, false, null, true, 0]);
    expect(bar()?.querySelector("[data-part=heading]")?.textContent).toBe("1 change not applied");
  });

  test("a second Apply press while one waits sends nothing more", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    const app = mountApp({ fixture: SEED });
    await openSettings("repositories");
    await stepUp();
    const release = app.transport.hold();
    await userEvent.click(barButton("apply-settings"));

    await userEvent.click(barButton("apply-settings"), { force: true });
    await act(async () => release());

    await waitFor(() => expect(bar()?.querySelector("[data-part=heading]")?.textContent).toBe("1 change applied"));
    expect(sentKinds(app)).toEqual(["repoSettings"]);
  });

  test("Dismiss on the applied bar hides it and sends nothing: Settings stays open on its section, the change applied", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    const app = mountApp({ fixture: SEED });
    await openSettings("repositories");
    await stepUp();
    await userEvent.click(barButton("apply-settings"));
    await waitFor(() => expect(bar()?.querySelector("[data-part=heading]")?.textContent).toBe("1 change applied"));
    const sent = sentKinds(app);

    await userEvent.click(within(bar()!).getByRole("button", { name: "Dismiss" }));

    expect([bar(), dialog().open, shownSections(), sentKinds(app)]).toEqual([null, true, ["repositories"], sent]);
    expect(stateOf("repositories")).toMatch(/1 set here/);
  });

  test("a press that takes the bar's button away moves the focus on, never to the page: Apply to Undo, Undo to Dismiss, Dismiss to the section's heading", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings("repositories");
    await stepUp();

    await userEvent.click(barButton("apply-settings"));
    await waitFor(() => expect(document.activeElement).toBe(bar()?.querySelector("[data-action=undo-settings]")));
    await userEvent.click(barButton("undo-settings"));
    await waitFor(() => expect(document.activeElement).toBe(bar()?.querySelector("[data-action=dismiss-settings-bar]")));
    await userEvent.click(barButton("dismiss-settings-bar"));

    await waitFor(() => expect(document.activeElement).toBe(within(main()).getByRole("heading", { name: "Repositories" })));
  });

  test("an Undo the engine refuses takes Undo away with nothing to go to: the focus goes to the bar's heading", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    const app = mountApp({ fixture: SEED });
    await openSettings("repositories");
    await stepUp();
    await userEvent.click(barButton("apply-settings"));
    await waitFor(() => expect(document.activeElement).toBe(bar()?.querySelector("[data-action=undo-settings]")));
    app.transport.failNext("invalid");

    await userEvent.click(barButton("undo-settings"));

    await waitFor(() => expect(bar()?.dataset["mode"]).toBe("failed"));
    await waitFor(() => expect(document.activeElement).toBe(bar()?.querySelector("[data-part=heading]")));
  });


  test("Discard focuses the section's heading on a desktop, and on the phone the screen's heading in the head bar", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings("repositories");
    await stepUp();
    await userEvent.click(barButton("discard-settings"));
    const wide = document.activeElement === within(main()).getByRole("heading", { name: "Repositories" });
    unmountAll();

    await page.viewport(...PHONE_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings("repositories");
    await stepUp();
    await userEvent.click(barButton("discard-settings"));

    expect(wide).toBe(true);
    await waitFor(() => expect(document.activeElement).toBe(within(dialog().querySelector<HTMLElement>(":scope > div")!).getByRole("heading", { name: "Repositories" })));
  });


  test("Escape with staged changes asks too, and Discard closes Settings and drops them", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: "working" });
    await openSettings("repositories");
    await stepUp();
    await openSection("repositories");
    await ceilingDown();

    await userEvent.keyboard("{Escape}");
    const asked = { open: discardAsk()?.open, two: screen.queryByRole("dialog", { name: "Discard 2 changes?" }) !== null, settings: dialog().open };
    await userEvent.click(within(discardAsk()!).getByRole("button", { name: "Discard" }));
    const closed = dialog().open;
    await openSettings("repositories");

    expect(asked).toEqual({ open: true, two: true, settings: true });
    expect(closed).toBe(false);
    expect([chosen(), bar()]).toEqual(["haiku, medium", null]);
  });

  test("on a phone Escape on a section goes back to the list first; on the list a staged change asks", async () => {
    await page.viewport(...PHONE_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings("repositories");
    await stepUp();

    await userEvent.keyboard("{Escape}");
    const back = { shown: shownSections(), asked: discardAsk()?.open ?? false };
    await userEvent.keyboard("{Escape}");

    expect(back).toEqual({ shown: [], asked: false });
    expect([discardAsk()?.open, dialog().open]).toEqual([true, true]);
  });

  test("on a phone the bar is the sheet's foot, on the list and on a section", async () => {
    await page.viewport(...PHONE_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings("repositories");
    await stepUp();
    const onSection = bar()?.parentElement?.parentElement === dialog();

    await userEvent.click(dialog().querySelector<HTMLElement>("[data-action=back-to-sections]")!);

    expect(onSection).toBe(true);
    expect(main().querySelector("[data-part=settings-nav]")).not.toBeNull();
    expect(bar()?.parentElement?.parentElement).toBe(dialog());
    expect(row("repositories").textContent).toContain("1");
  });

  test("while an Apply waits Close still works: Discard closes, and the late reply sends nothing more (Ruling SP-10)", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    // Two steps: acme/demo's repoSettings doc first, the Remote HUD's gateway.set last.
    const app = mountApp({ fixture: "working", gateway: GATEWAY_PAIRED });
    await openSettings("repositories");
    await stepUp();
    await openSection("remote");
    await userEvent.click(within(dialog()).getByRole("switch", { name: "Pair by itself" }));
    const release = app.transport.hold();
    await userEvent.click(barButton("apply-settings"));
    const busy = barButton("apply-settings").textContent;

    await userEvent.click(within(dialog()).getByRole("button", { name: "Close" }));
    await userEvent.click(within(discardAsk()!).getByRole("button", { name: "Discard" }));
    await act(async () => release());
    await waitFor(() => expect(app.transport.inbox().some((doc) => doc.kind === "repoSettings")).toBe(true));
    await openSettings("repositories");

    expect(busy).toBe("Applying…");
    expect(sentKinds(app)).toEqual(["repoSettings"]);
    expect(bar()).toBeNull();
  });

  test("an Apply that lands under the close question empties the draft: the question goes, never reading Discard 0 changes?, and Settings stays with its applied bar", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    const app = mountApp({ fixture: SEED });
    await openSettings("repositories");
    await stepUp();
    const release = app.transport.hold();
    await userEvent.click(barButton("apply-settings"));
    await userEvent.click(within(dialog()).getByRole("button", { name: "Close" }));
    const asked = discardAsk()?.open;

    await act(async () => release());

    await waitFor(() => expect(bar()?.querySelector("[data-part=heading]")?.textContent).toBe("1 change applied"));
    expect(asked).toBe(true);
    expect([discardAsk(), screen.queryByRole("dialog", { name: "Discard 0 changes?" }), dialog().open]).toEqual([null, null, true]);
  });

  /** What Chromium does at a close request it no longer lets the page refuse (Android's second system Back): a cancel that is not cancelable, then the close. */
  const forceClose = async () => {
    dialog().dispatchEvent(new Event("cancel", { cancelable: false }));
    dialog().close();
    await waitFor(() => expect(document.activeElement).toBe(screen.getByTestId("settings")));
  };

  test("a close the page could not refuse keeps the draft: the next open shows it on its section with its bar, and nothing was sent (Ruling SP-11)", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    const app = mountApp({ fixture: "working" });
    await openSettings("repositories");
    await ceilingDown();
    await openSection("hosts");

    await forceClose();
    const closed = dialog().open;
    await openSettings();

    expect(closed).toBe(false);
    expect(shownSections()).toEqual(["repositories"]);
    expect(bar()?.querySelector("[data-part=heading]")?.textContent).toBe("1 change not applied");
    // The repository opens on its Setup tab; the staged bound is on Models.
    await showModels();
    expect(within(dialog()).getByRole("group", { name: "Highest model" }).querySelector("[data-part=staged-mark]")?.textContent).toMatch(/^STAGED/);
    expect(sentKinds(app)).toEqual([]);
  });

  test("a kept draft whose live value moved while Settings was closed reads changed elsewhere at the next open; on a phone it opens on its section", async () => {
    await page.viewport(...PHONE_WINDOW);
    const app = mountApp({ fixture: SEED });
    await openSettings("repositories");
    await stepUp();

    await forceClose();
    const doc = otherDevice();
    await act(async () => {
      await app.transport.send({ type: "inbox.add", req: "other-device", id: inboxId(doc), doc });
    });
    await openSettings();

    expect(shownSections()).toEqual(["repositories"]);
    // The repository opens on its Setup tab; the staged bound is on Models.
    await showModels();
    expect(within(dialog()).getByRole("group", { name: "Lowest model" }).querySelector("[data-part=staged-mark]")?.textContent).toBe(
      "STAGED · was default (haiku, medium) · changed elsewhere: now haiku, medium",
    );
    expect(bar()?.querySelector("[data-part=heading]")?.textContent).toBe("1 change not applied");
  });

  test("an Apply that waits at a forced close runs to its end: what landed leaves the draft, and the next open shows no bar to undo", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    const app = mountApp({ fixture: SEED });
    await openSettings("repositories");
    await stepUp();
    const release = app.transport.hold();
    await userEvent.click(barButton("apply-settings"));

    await forceClose();
    await act(async () => release());
    await waitFor(() => expect(app.transport.inbox().some((doc) => doc.kind === "repoSettings")).toBe(true));
    await openSettings("repositories");
    // The run settles: what landed leaves the draft, so the row's staged mark goes.
    await waitFor(() => expect(dialog().querySelector("[data-part=staged-mark]")).toBeNull());
    await act(async () => undefined);

    expect(sentKinds(app)).toEqual(["repoSettings"]);
    expect(chosen()).toBe("sonnet, medium");
    expect(bar()).toBeNull();
  });

  test("after an Apply a forced close drops its Undo, as any close does: the next open shows no bar", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: "working" });
    await openSettings("repositories");
    await stepUp();
    await userEvent.click(barButton("apply-settings"));
    await waitFor(() => expect(bar()?.querySelector("[data-part=heading]")?.textContent).toBe("1 change applied"));

    await forceClose();
    await openSettings();

    expect(bar()).toBeNull();
  });

  test("while an Apply waits the bar's Discard still works and drops the rest", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    // Two steps: acme/demo's repoSettings doc first, the Remote HUD's gateway.set last.
    const app = mountApp({ fixture: "working", gateway: GATEWAY_PAIRED });
    await openSettings("repositories");
    await stepUp();
    await openSection("remote");
    await userEvent.click(within(dialog()).getByRole("switch", { name: "Pair by itself" }));
    const release = app.transport.hold();
    await userEvent.click(barButton("apply-settings"));

    await userEvent.click(barButton("discard-settings"));
    await act(async () => release());
    await waitFor(() => expect(app.transport.inbox().some((doc) => doc.kind === "repoSettings")).toBe(true));

    expect(bar()).toBeNull();
    expect(sentKinds(app)).toEqual(["repoSettings"]);
    expect(within(dialog()).getByRole("switch", { name: "Pair by itself" }).getAttribute("aria-checked")).toBe("true");
  });

  test("a live value moved by another device: the row says changed elsewhere, and Apply sends the staged value (Review Focus 2)", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    const app = mountApp({ fixture: SEED });
    await openSettings("repositories");
    await stepUp();
    const doc = otherDevice();

    await act(async () => {
      await app.transport.send({ type: "inbox.add", req: "other-device", id: inboxId(doc), doc });
    });

    const mark = within(dialog()).getByRole("group", { name: "Lowest model" }).querySelector("[data-part=staged-mark]")?.textContent;
    expect(mark).toBe("STAGED · was default (haiku, medium) · changed elsewhere: now haiku, medium");
    expect(chosen()).toBe("sonnet, medium");
    await userEvent.click(barButton("apply-settings"));
    await waitFor(() => expect(bar()?.querySelector("[data-part=heading]")?.textContent).toBe("1 change applied"));
    expect(chosen()).toBe("sonnet, medium");
  });


});

describe("Changed from default and Search (S9, S10)", () => {
  /** A Run on acme/demo and acme/api, acme/api's floor set here; and acme/demo's ceiling. */
  const TWO_REPOS = seeded({
    batch: { ...SAMPLES.batch, state: "working", repos: ["acme/api", "acme/demo"] },
    inbox: [repoDoc("acme/api", { workerFloor: "c2/medium" }), repoDoc("acme/demo", { workerCeiling: "c2/high" }, "2026-11-10T09:01:00.000Z")],
  });
  /** The Remote HUD on, on a port of its own, pair by itself off its default. */
  const GATEWAY_MOVED: GatewayView = { enabled: true, port: 18800, listening: true, error: null, pairByItself: false, devicesChangeWhatRuns: false, changes: [], channel: "socket", tailscale: { state: { kind: "missing" }, dnsName: null, login: null, tagged: false, serve: { kind: "off" } }, asks: [], devices: [] };
  const links = () => [...main().querySelectorAll<HTMLElement>("[data-setting-link]")].map((each) => each.dataset["settingLink"]);
  const link = (key: string) => main().querySelector<HTMLElement>(`[data-setting-link="${key}"]`)!;
  const pressLink = (key: string) => userEvent.click(link(key).querySelector<HTMLElement>("button")!);
  const searchField = () => dialog().querySelector<HTMLInputElement>("[data-part=settings-search]")!;
  const results = () => main().querySelector<HTMLElement>("[data-part=search-results]");
  const selectedTab = () => dialog().querySelector<HTMLElement>("[data-repo-tab][aria-selected=true]")?.dataset["repoTab"];
  const sentCount = (app: ReturnType<typeof mountApp>) => app.transport.sent.filter((request) => request.type === "inbox.add" || request.type === "gateway.set").length;

  test("Changed lists every setting off its default or staged, its count the rail's, a staged one old → staged", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: TWO_REPOS, gateway: GATEWAY_MOVED });
    await openSettings("remote");
    await userEvent.click(within(dialog()).getByRole("switch", { name: "Pair by itself" }));

    await openSection("changed");

    expect(links()).toEqual(["repo:acme/api:workerFloor", "repo:acme/demo:workerCeiling", "remote.pairByItself"]);
    expect(row("changed").querySelector("[data-part=count]")!.textContent).toBe("3");
    expect(link("remote.pairByItself").querySelector("[data-part=staged-mark]")?.textContent).toBe("off → on");
    expect(link("repo:acme/api:workerFloor").querySelector("[data-part=crumb]")?.textContent).toBe("REPOSITORIES › acme/api");
  });

  test("a press opens the setting's section with its row focused, a repository's rule on its repository's tab", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: TWO_REPOS });
    await openSettings("changed");

    // acme/demo is the second tab: the first, acme/api, is what Repositories opens on.
    await pressLink("repo:acme/demo:workerCeiling");

    expect(shownSections()).toEqual(["repositories"]);
    expect(selectedTab()).toBe("acme/demo");
    expect(document.activeElement).toBe(document.getElementById(settingElementId("repo:acme/demo:workerCeiling")));
    // The tabs still move, and a later visit opens on the first repository again.
    await userEvent.click(dialog().querySelector<HTMLElement>('[data-repo-tab="acme/api"]')!);
    expect(selectedTab()).toBe("acme/api");
    await userEvent.click(row("limits"));
    await userEvent.click(row("repositories"));
    expect(selectedTab()).toBe("acme/api");
  });

  test("a tab picked by hand after a link stays picked through a search typed and cleared", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: TWO_REPOS });
    await openSettings("changed");
    await pressLink("repo:acme/demo:workerCeiling");

    await userEvent.click(dialog().querySelector<HTMLElement>('[data-repo-tab="acme/api"]')!);
    await userEvent.type(searchField(), "floor");
    await userEvent.clear(searchField());

    expect([shownSections(), selectedTab()]).toEqual([["repositories"], "acme/api"]);
  });

  test("the row a link opened is marked as landed, which goes at the next press or after about two seconds", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: TWO_REPOS });
    const landed = () => [...dialog().querySelectorAll<HTMLElement>("[data-landed]")].map((each) => each.id);
    await openSettings("changed");

    await pressLink("repo:acme/demo:workerCeiling");
    const marked = landed();
    const edge = getComputedStyle(document.getElementById(settingElementId("repo:acme/demo:workerCeiling"))!).outlineStyle;
    await userEvent.click(dialog().querySelector<HTMLElement>('[data-repo-tab="acme/api"]')!);
    const afterPress = landed();
    await openSection("changed");
    await pressLink("repo:acme/api:workerFloor");
    const again = landed();

    expect([marked, edge, afterPress, again]).toEqual([[settingElementId("repo:acme/demo:workerCeiling")], "solid", [], [settingElementId("repo:acme/api:workerFloor")]]);
    await waitFor(() => expect(landed()).toEqual([]), { timeout: 3000 });
  });

  test("Use default on a Changed row stages none: the Apply bar shows it, and nothing is sent before Apply", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    const app = mountApp({ fixture: TWO_REPOS });
    await openSettings("changed");
    const before = sentCount(app);

    await userEvent.click(within(link("repo:acme/api:workerFloor")).getByRole("button", { name: "Use default for Lowest model" }));

    expect(link("repo:acme/api:workerFloor").querySelector("[data-part=staged-mark]")?.textContent).toBe("sonnet, medium → default (haiku, medium)");
    expect(link("repo:acme/api:workerFloor").querySelector("[data-action=use-default]")).toBeNull();
    expect(dialog().querySelector("[data-part=apply-bar] [data-part=heading]")?.textContent).toBe("1 change not applied");
    expect(sentCount(app)).toBe(before);
  });

  test("typing in the search shows what it finds in place of the section, and clearing it returns to that section", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: TWO_REPOS });
    await openSettings("hosts");

    await userEvent.type(searchField(), "floor");
    const found = { links: links(), sections: shownSections(), current: dialog().querySelector("[aria-current=true]") };
    await userEvent.clear(searchField());

    // My defaults' lowest model is a floor too (user-flow P4, D23).
    expect(found).toEqual({ links: ["repo:acme/api:workerFloor", "repo:acme/demo:workerFloor", "mine:workerFloor"], sections: ["search-results"], current: null });
    expect(results()).toBeNull();
    expect(shownSections()).toEqual(["hosts"]);
    expect(row("hosts").getAttribute("aria-current")).toBe("true");
  });

  test("a section found is a link to it, a setting found opens its row; either clears the search", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: TWO_REPOS, gateway: GATEWAY_MOVED });
    await openSettings();
    await userEvent.type(searchField(), "host");

    await userEvent.click(results()!.querySelector<HTMLElement>("[data-action=open-section][data-section=hosts]")!);
    const opened = { sections: shownSections(), search: searchField().value };
    await userEvent.type(searchField(), "by itself");
    await pressLink("remote.pairByItself");

    expect(opened).toEqual({ sections: ["hosts"], search: "" });
    expect(shownSections()).toEqual(["gateway"]);
    expect(searchField().value).toBe("");
    expect(document.activeElement).toBe(document.getElementById(settingElementId("remote.pairByItself")));
  });

  test("with the Remote HUD off and no Tailscale its pair by itself link still lands on its row", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings();
    await userEvent.type(searchField(), "by itself");

    await pressLink("remote.pairByItself");

    expect(shownSections()).toEqual(["gateway"]);
    expect(document.activeElement).toBe(document.getElementById(settingElementId("remote.pairByItself")));
  });

  test("a search that finds nothing says so; one of blanks alone shows the section", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings("hosts");

    await userEvent.type(searchField(), "   ");
    const blank = shownSections();
    await userEvent.type(searchField(), "xyzzy");

    expect(blank).toEqual(["hosts"]);
    expect(within(results()!).getByRole("heading", { level: 3 }).textContent).toBe('Nothing matches "xyzzy"');
  });

  test("Escape while a result has the focus clears the search, and Settings stays open", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: TWO_REPOS });
    await openSettings("limits");
    await userEvent.type(searchField(), "floor");
    link("repo:acme/demo:workerFloor").querySelector<HTMLElement>("button")!.focus();

    await userEvent.keyboard("{Escape}");

    expect([dialog().open, searchField().value, shownSections()]).toEqual([true, "", ["limits"]]);
    expect(document.activeElement).toBe(searchField());
  });

  test("a remote tab finds no Remote HUD setting in Changed or Search, and its links send nothing (Review Focus 5)", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    const found: Record<string, unknown> = {};
    for (const role of ["desktop", "remote"] as const) {
      const app = mountApp({ fixture: TWO_REPOS, gateway: GATEWAY_MOVED, role });
      await openSettings("changed");
      const changed = links();
      await userEvent.type(searchField(), "by itself");
      const searched = links();
      const before = sentCount(app);
      if (role === "remote") {
        await userEvent.clear(searchField());
        await pressLink("repo:acme/api:workerFloor");
      }
      found[role] = { changed, searched, sent: sentCount(app) - before };
      unmountAll();
    }

    expect(found).toEqual({
      // The Remote HUD's pair by itself only on the desktop.
      desktop: { changed: ["repo:acme/api:workerFloor", "repo:acme/demo:workerCeiling", "remote.pairByItself"], searched: ["remote.pairByItself"], sent: 0 },
      remote: { changed: ["repo:acme/api:workerFloor", "repo:acme/demo:workerCeiling"], searched: [], sent: 0 },
    });
  });

  test("on a phone Changed is a screen with Back, and a link opens its section with its row focused", async () => {
    await page.viewport(...PHONE_WINDOW);
    mountApp({ fixture: TWO_REPOS });
    await openSettings("changed");

    const screenOf = { heading: document.activeElement?.textContent, back: dialog().querySelector("[data-action=back-to-sections]") !== null, nav: main().querySelector("[data-part=settings-nav]") };
    await pressLink("repo:acme/demo:workerCeiling");

    // The phone's head bar says it short; the section's own heading keeps the long name (S-d).
    expect(screenOf).toEqual({ heading: "Changed", back: true, nav: null });
    expect([shownSections(), selectedTab()]).toEqual([["repositories"], "acme/demo"]);
    expect(document.activeElement).toBe(document.getElementById(settingElementId("repo:acme/demo:workerCeiling")));
  });

  test("on a phone the results are a screen with Back under the field, which keeps the focus while typing; Back clears it", async () => {
    await page.viewport(...PHONE_WINDOW);
    mountApp({ fixture: TWO_REPOS });
    await openSettings();

    await userEvent.type(searchField(), "merge");
    const typing = {
      value: searchField().value,
      focused: document.activeElement === searchField(),
      back: within(dialog()).queryByRole("heading", { name: "Search" }) !== null,
      sections: [...main().querySelectorAll<HTMLElement>("[data-part=settings-nav] [data-action=open-section]:not([data-section=changed])")].length,
      found: results()?.querySelector("[data-action=open-section][data-section=repositories]") !== null,
    };
    await userEvent.click(dialog().querySelector<HTMLElement>("[data-action=back-to-sections]")!);

    expect(typing).toEqual({ value: "merge", focused: true, back: true, sections: 0, found: true });
    expect([searchField().value, results(), rowIds()]).toEqual(["", null, ["hosts", "repositories", "myDefaults", "limits", "remote", "about", "quit"]]);
    expect(document.activeElement).toBe(searchField());
  });
});

describe("Hosts' Add SSH machine step", () => {
  const backs = () => [...dialog().querySelectorAll<HTMLElement>("[data-action=back-to-sections], [data-action=back-to-hosts]")].map((back) => back.dataset["action"]);
  const step = () => dialog().querySelector("[data-part=hosts] [data-part=add-ssh]");
  const openAdd = () => userEvent.click(dialog().querySelector<HTMLElement>("[data-action=open-add-ssh]")!);

  test("on the phone one Back shows at a time: the step's own, which goes back to the hosts, then the section's", async () => {
    await page.viewport(...PHONE_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings("hosts");
    expect(backs()).toEqual(["back-to-sections"]);
    await openAdd();
    expect(backs()).toEqual(["back-to-hosts"]);

    await userEvent.click(dialog().querySelector<HTMLElement>("[data-action=back-to-hosts]")!);
    expect(step()).toBeNull();
    expect(backs()).toEqual(["back-to-sections"]);
    expect(document.activeElement).toBe(dialog().querySelector("[data-action=open-add-ssh]"));
  });

  test("on the phone the step's Back keeps its alias for the next open", async () => {
    await page.viewport(...PHONE_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings("hosts");
    await openAdd();
    expect(within(dialog().querySelector<HTMLElement>(":scope > div")!).getByRole("heading", { name: "Add SSH machine" })).toBeTruthy();
    await userEvent.type(dialog().querySelector<HTMLInputElement>("[data-part=ssh-alias]")!, "acme-box");

    await userEvent.click(dialog().querySelector<HTMLElement>("[data-action=back-to-hosts]")!);
    await openAdd();

    expect(dialog().querySelector<HTMLInputElement>("[data-part=ssh-alias]")!.value).toBe("acme-box");
  });

  test("on the phone Escape steps out of the step first, then back to the list, then closes", async () => {
    await page.viewport(...PHONE_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings("hosts");
    await openAdd();
    await userEvent.type(dialog().querySelector<HTMLInputElement>("[data-part=ssh-alias]")!, "acme-box");

    await userEvent.keyboard("{Escape}");
    expect([dialog().open, step(), shownSections()]).toEqual([true, null, ["hosts"]]);
    expect(document.activeElement).toBe(dialog().querySelector("[data-action=open-add-ssh]"));
    await userEvent.keyboard("{Escape}");
    expect([dialog().open, shownSections()]).toEqual([true, []]);
    await userEvent.keyboard("{Escape}");
    expect(dialog().open).toBe(false);
  });

  test("on a desktop Escape steps out of the step before it closes Settings", async () => {
    await page.viewport(...DESKTOP_WINDOW);
    mountApp({ fixture: SEED });
    await openSettings("hosts");
    await openAdd();

    await userEvent.keyboard("{Escape}");
    expect([dialog().open, step()]).toEqual([true, null]);
    await userEvent.keyboard("{Escape}");
    expect(dialog().open).toBe(false);
  });
});
