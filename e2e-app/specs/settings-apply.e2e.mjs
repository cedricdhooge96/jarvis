import { connect } from "node:net";
import { LOCAL_HOST } from "../scenarios.mjs";
import { closeSettings, flowLayer, freePort, openSection, openSettings, readStore as store, sendFlows, typeOver, waitInPage, waitUntil, withStep } from "../support.mjs";

// Settings' draft against the real engine in the built app (Settings plan): a staged value goes out
// only on Apply and the Apply bar settles on the engine's snapshot. Limits and usage (user-flow P3
// Task 17): a machine's agents at once and a usage rule, applied and undone. A flows doc whose
// cherry-pick pattern does not compile is refused with the engine's reason (user-flow P4: the rule is
// step 14's; the Apply bar that shows the refusal for it comes with the Flows tab). The Remote HUD's one setting, "pair by
// itself", applied and undone; the gateway set on a free port really listens on loopback and stops again (turning it on is
// TURN ON WITH TAILSCALE since user-flow P6, an action the engine performs from its Task 9, so the request goes straight
// to the engine here). Last, Escape pressed on the keyboard, WebKitGTK's only cover for it: the Discard
// and Quit questions, Settings.

const BAR = "[data-part='settings-dialog'] [data-part='apply-bar']";
const GATEWAY_STATE = "[data-part='settings-dialog'] [data-part='gateway'] [data-part='gateway-state']";
const PAIR_BY_ITSELF = "[data-part='settings-dialog'] [data-part='gateway'] [data-action='pair-by-itself']";
const REMOTE_SWITCH = "[data-part='settings-dialog'] [data-part='gateway'] [data-action='remote-switch']";

/** The Apply bar as the page shows it: its mode, heading and reason lines; null when there is none. */
function bar() {
  return browser.execute((sel) => {
    const section = document.querySelector(sel);
    return section === null
      ? null
      : {
          mode: section.dataset.mode,
          heading: section.querySelector("[data-part='heading']")?.textContent,
          reasons: [...section.querySelectorAll("[data-part='reason']")].map((reason) => reason.textContent),
        };
  }, BAR);
}

/** Waits until the Apply bar is in `mode` with `heading`; resolves with it. */
function waitForBar(mode, heading) {
  return waitUntil(
    async () => {
      const shown = await bar();
      return shown?.mode === mode && shown.heading === heading && shown;
    },
    { message: `the Apply bar ${mode}: ${heading}` },
  ).catch(async (error) => {
    throw new Error(`${error.message}; it shows ${JSON.stringify(await bar())}`);
  });
}

/** Presses one of the Apply bar's buttons: `apply-settings`, `undo-settings` or `discard-settings`. */
async function pressBar(action) {
  const button = await $(`${BAR} [data-action='${action}']`);
  await waitUntil(async () => (await button.getAttribute("aria-disabled")) !== "true", { message: `${action} pressable` });
  await button.click();
}

/** The usage rules the engine holds: the newest taken `settings` doc's (`UsageRules::of_inbox`), or null. */
function usageRules() {
  const docs = Object.entries(store().inbox)
    .filter(([, doc]) => doc.kind === "settings" && doc.doneAt && doc.note === null && doc.usageRules)
    .sort(([a], [b]) => a.localeCompare(b));
  return docs.at(-1)?.[1].usageRules ?? null;
}

/** This machine's agents at once as the engine stores it (2, the local default, when the store names none). */
function machineAgents() {
  return store().hosts.find((host) => host.name === LOCAL_HOST)?.settings.agentsAtOnce ?? 2;
}

/** Whether something accepts a TCP connection on `127.0.0.1:<port>`. */
function accepts(port) {
  return new Promise((done) => {
    const socket = connect(port, "127.0.0.1");
    socket.once("connect", () => {
      socket.destroy();
      done(true);
    });
    socket.once("error", () => done(false));
  });
}

/** The gateway's port in `store.json`, or undefined before any Apply. */
function storedPort() {
  return store().gateway?.settings?.port;
}

/** The stored "pair by itself" switch (on by default, `PAIR_BY_ITSELF_DEFAULT`). */
function storedPairByItself() {
  return store().gateway?.pairByItself ?? true;
}

/** A switch's `aria-checked` and tone, as the page shows it. */
function switchShown(selector) {
  return browser.execute((sel) => {
    const control = document.querySelector(sel);
    return control === null ? null : { checked: control.getAttribute("aria-checked"), tone: control.dataset.tone };
  }, selector);
}

/** What `engine_send` answers a `gateway.set` that turns the gateway on or off on `port`: null when the engine took it. */
function sendGateway(enabled, port) {
  return browser.execute(
    (request) => window.__TAURI_INTERNALS__.invoke("engine_send", { request }).then(
      () => null,
      (reason) => String(reason),
    ),
    { type: "gateway.set", req: `e2e-gateway-${enabled}-${port}`, enabled, port, pairByItself: true },
  );
}

/** What `engine_send` answers a `gateway.set` of `port`: null when the engine took it, else its refusal text. */
function sendGatewayPort(port) {
  return browser.execute(
    (request) => window.__TAURI_INTERNALS__.invoke("engine_send", { request }).then(
      () => null,
      (reason) => String(reason),
    ),
    { type: "gateway.set", req: `e2e-port-${port}`, enabled: false, port },
  );
}

describe("Settings' Apply against the real engine: Limits and usage, the Remote HUD, Undo, an Apply the engine refuses, a refused port, Escape", () => {
  it("Limits: Apply sends a staged agents at once on This machine (its hosts.set) and a usage rule (a settings doc); Undo sends both back", async () => {
    await openSettings("limits");
    const limits = "[data-part='settings-dialog'] [data-part='limits']";
    expect(machineAgents()).toBe(2);

    await $(`${limits} [data-machine='${LOCAL_HOST}'] [data-action='step-machine-agents'][data-step='1']`).click();
    await typeOver(`${limits} [data-rule='askAbove'] [data-part='usage-rule-at']`, "70");
    await waitForBar("staged", "2 changes not applied");
    // Staged only: nothing went to the engine yet.
    expect(machineAgents()).toBe(2);
    expect(usageRules()).toBeNull();
    await pressBar("apply-settings");
    await waitForBar("applied", "2 changes applied");
    await waitUntil(() => machineAgents() === 3, { message: "the engine took 3 agents at once on This machine" });
    await waitUntil(() => usageRules()?.askAbove === 70, { message: "the engine took the ask-above rule at 70" });
    expect(usageRules().holdAbove).toBe(95);
    // Issue #96: the new-work rule goes with the doc, at its default.
    expect(usageRules().holdNewAbove).toBe(80);

    await pressBar("undo-settings");
    await waitForBar("undone", "2 changes undone");
    await waitUntil(() => machineAgents() === 2, { message: "2 agents at once back on This machine" });
    await waitUntil(() => usageRules()?.askAbove === 80, { message: "the ask-above rule back at 80" });
    await closeSettings();
  });

  it("engine only, no HUD: the engine refuses a flows doc whose cherry-pick pattern does not compile, and says why", async () => {
    // The cherry-pick rule is step 14's since user-flow P4 (D2). This case checks the engine alone: the doc goes as
    // the Flows tab's Apply would send it, and the engine compiles the pattern (`flow::cherry_pick_patterns`). The
    // Apply bar that shows this refusal comes back with the Flows tab (the P4 plan's Task 13).
    const layer = withStep(flowLayer(), "afterMerge", { options: { cherryPick: { field: "Sprint", pattern: "release-(", branch: "release/" + "$" + "1" } } });

    const { id, reply, doc } = await sendFlows("acme/demo", layer);

    // Refused at `inbox.add` (`flow::refusal`): never stored, so never taken.
    expect(reply.ok).toBe(false);
    expect(reply.error.code).toBe("invalid");
    expect(reply.error.message).toMatch(/^feature: cherryPick pattern is not a valid pattern: /m);
    expect(doc).toBeNull();
    expect(store().inbox[id]).toBeUndefined();
  });

  it("Apply sends a staged pair by itself, and Undo sends it back", async () => {
    await openSettings("remote");
    expect(storedPairByItself()).toBe(true);

    await $(PAIR_BY_ITSELF).click();
    await waitForBar("staged", "1 change not applied");
    // Staged only: nothing went to the engine yet.
    expect(storedPairByItself()).toBe(true);
    await pressBar("apply-settings");
    await waitForBar("applied", "1 change applied");
    await waitUntil(() => storedPairByItself() === false, { message: "the engine took pair by itself off" });

    await pressBar("undo-settings");
    await waitForBar("undone", "1 change undone");
    await waitUntil(() => storedPairByItself() === true, { message: "pair by itself back on in store.json" });
    await waitUntil(async () => (await switchShown(PAIR_BY_ITSELF))?.checked === "true", { message: "the switch back on" });
    await closeSettings();
  });

  it("the engine refuses a port below 1024 and keeps the port it had", async () => {
    // The port field refuses such a port before it sends (`portOf`), so the Apply bar cannot show this
    // refusal (the cherry-pick case above shows the bar), and the engine's answer comes back as a frame the
    // store does not hold. The request goes straight to the engine, as the shell sends it.
    const port = storedPort() ?? 18765;
    const rev = store().rev;

    expect(await sendGatewayPort(80)).toBeNull();
    // The later frame: one actor takes the requests in order, so once the valid port sent after it is stored,
    // the refused one was read; it committed nothing, as the store's one new `rev` is the valid port's.
    expect(await sendGatewayPort(18799)).toBeNull();
    await waitUntil(() => storedPort() === 18799, { message: "a valid port taken after the refused one" });
    expect(store().rev).toBe(rev + 1);
    expect(await sendGatewayPort(port)).toBeNull();
    await waitUntil(() => storedPort() === port, { message: "the first port back" });
  });

  it("the gateway set on a free port listens on loopback, the section says so, and off again stops listening", async () => {
    const port = await freePort();
    await openSettings("remote");
    expect((await switchShown(REMOTE_SWITCH))?.checked).toBe("false");

    expect(await sendGateway(true, port)).toBeNull();
    await waitInPage((sel, line) => document.querySelector(sel)?.textContent === line, [GATEWAY_STATE, `listening on 127.0.0.1:${port}`], {
      message: `the Remote HUD listening on ${port}`,
    });
    expect((await switchShown(REMOTE_SWITCH))?.checked).toBe("true");
    expect(await accepts(port)).toBe(true);
    expect(store().gateway.settings).toEqual({ enabled: true, port });

    expect(await sendGateway(false, port)).toBeNull();
    await waitUntil(async () => (await switchShown(REMOTE_SWITCH))?.checked === "false", { message: "the switch off" });
    await waitUntil(async () => !(await accepts(port)), { message: `nothing listening on ${port}` });
    expect(store().gateway.settings).toEqual({ enabled: false, port });
    await closeSettings();
  });

  it("Escape on the keyboard, on WebKitGTK: a staged change asks first, a question closes alone, and with nothing staged Settings closes and opens again", async () => {
    await openSettings("remote");
    await $(PAIR_BY_ITSELF).click();
    await waitForBar("staged", "1 change not applied");

    // A real key press through WebDriver: the Dialog answers it on the key, so no native `cancel` comes after it.
    await browser.keys("Escape");
    await waitForDialogs({ settings: true, discard: true, quit: false }, "Escape with a staged change asks Discard 1 change?");
    expect(await browser.execute((sel) => document.querySelector(sel)?.textContent, `${DISCARD} h2`)).toBe("Discard 1 change?");
    // Escape on the question is Keep editing: only the question closes, the draft stays.
    await browser.keys("Escape");
    await waitForDialogs({ settings: true, discard: false, quit: false }, "Escape on the question closes only it");
    await waitForBar("staged", "1 change not applied");
    expect(await switchShown(PAIR_BY_ITSELF)).toEqual({ checked: "false", tone: "staged" });
    // The focus goes back to what opened the question (Close, which Escape stands in for), not to what held it before.
    expect(await focused("[data-part='settings-dialog'] [data-action='close-dialog']")).toBe(true);

    // Quit with the change still staged: Quit asks, and Escape closes only that question.
    await openSection("quit");
    await $("[data-part='settings-dialog'] [data-part='quit-section'] [data-part='quit'] [data-action='quit']").click();
    await waitForDialogs({ settings: true, discard: false, quit: true }, "Quit with a staged change asks first");
    await browser.keys("Escape");
    await waitForDialogs({ settings: true, discard: false, quit: false }, "Escape on the Quit question closes only it");
    // The app still runs (the page answers), and the focus is back on Quit.
    expect(await focused("[data-part='settings-dialog'] [data-part='quit-section'] [data-action='quit']")).toBe(true);

    // Nothing staged: Escape closes Settings at once, and Settings opens again right after.
    await openSection("remote");
    await pressBar("discard-settings");
    await waitUntil(async () => (await bar()) === null, { message: "no Apply bar after Discard" });
    await browser.keys("Escape");
    // Opened again at once, with no settle: a late `close` event of the Escape's close would close it again.
    await waitInPage(() => document.querySelector("[data-part='settings-dialog']")?.open === false, [], { message: "Escape with nothing staged closes Settings" });
    expect(await focused("[data-testid='settings']")).toBe(true);
    await openSettings("remote");
    await waitForDialogs({ settings: true, discard: false, quit: false }, "Settings open again");
    await closeSettings();
  });
});

const DISCARD = "[data-part='discard-changes-dialog']";

/** Which of Settings, its Discard question and Quit's question are open. */
function dialogsOpen() {
  return browser.execute(
    (discard) => ({
      settings: document.querySelector("[data-part='settings-dialog']")?.open === true,
      discard: document.querySelector(discard)?.open === true,
      quit: document.querySelector("[data-part='quit-staged-dialog']")?.open === true,
    }),
    DISCARD,
  );
}

/** Whether the element at `selector` holds the focus. */
function focused(selector) {
  return browser.execute((sel) => document.activeElement !== null && document.activeElement === document.querySelector(sel), selector);
}

/**
 * Waits until the dialogs are `wanted`, then reads them again a moment later: a second step on one
 * key (a native `cancel` after the prevented Escape, a close a frame late) would show only then.
 */
async function waitForDialogs(wanted, message) {
  const same = (shown) => JSON.stringify(shown) === JSON.stringify(wanted);
  await waitUntil(async () => same(await dialogsOpen()), { message }).catch(async (error) => {
    throw new Error(`${error.message}; open: ${JSON.stringify(await dialogsOpen())}`);
  });
  await browser.pause(500);
  expect(await dialogsOpen()).toEqual(wanted);
}
