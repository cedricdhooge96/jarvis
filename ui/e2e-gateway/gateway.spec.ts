// The remote HUD end to end (spec §6, Part B; Ruling RB-14): a real engine's gateway on the
// fakes, the production UI it serves, and Chromium as two paired devices on loopback, each paired
// with a code and PAIR on the desktop (user-flow P6: a tab first tries to pair by itself, which
// loopback refuses). One engine and its batch for the whole file, so the cases run in order, each
// on what the one before left.
import { expect, test, type Browser, type BrowserContext, type Page } from "@playwright/test";
import { Engine, engineLogTail, makeSite, PROTOCOL, removeSite, runToPermission, type Site } from "./engine.ts";

/** gh-17's pending Bash call (`fixtures/claude-relay/workers/gh-17.json`). */
const COMMAND = "npm install --save-exact left-pad";
/** The two browsers: each device is named from its `User-Agent` (D6), no name is typed. */
const LAPTOP_AGENT = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const PHONE_AGENT = "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36";
const LAPTOP = "Chrome on Mac";
const PHONE = "Chrome on Android";
/** Where the transport keeps the device's token (`ui/src/transport/web.ts`). */
const TOKEN_KEY = "jarvisHud.gatewayToken";

/** A one-pixel PNG, for the `blob:` image the CSP must let through. */
const PIXEL = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

let browserRef: Browser;
let site: Site;
let engine: Engine;
let laptop: Page;
let phone: Page;
const contexts: BrowserContext[] = [];
/** Every CSP violation and uncaught page error any tab saw, with the tab's name. */
const problems: string[] = [];

/** The gateway's page, as a browser on the desktop or behind `tailscale serve` opens it. */
function base(): string {
  return `http://127.0.0.1:${site.port}`;
}

/** A tab in a fresh browser profile (its own `localStorage`) of `userAgent`, watched for CSP violations. */
async function newTab(name: string, userAgent: string): Promise<Page> {
  const made = await browserRef.newContext({ viewport: { width: 1440, height: 900 }, timezoneId: "UTC", userAgent });
  contexts.push(made);
  // Init scripts run outside the page's CSP: each violation is logged where the listener below reads it.
  await made.addInitScript(() => {
    document.addEventListener("securitypolicyviolation", (event) => {
      console.error(`CSP violation: ${event.violatedDirective} blocked ${event.blockedURI || "inline"}`);
    });
  });
  const page = await made.newPage();
  page.on("console", (message) => {
    if (/Content Security Policy|CSP violation/i.test(message.text())) {
      problems.push(`${name}: ${message.text()}`);
    }
  });
  page.on("pageerror", (error) => problems.push(`${name}: ${error.message}`));
  return page;
}

/**
 * Pairs `page`, which the gateway names `name` from its browser: its join refused on loopback, the
 * code from `gateway.pair` at home typed on the pair screen alone, then PAIR on the desktop.
 */
async function pairAs(page: Page, name: string): Promise<void> {
  const { code } = await engine.pair();
  await page.goto(`${base()}/`);
  const screen = page.locator("[data-view='pair']");
  // The code only: no name is typed (D6).
  await expect(screen.locator("input[name='code']")).toBeVisible();
  await expect(screen.locator("input")).toHaveCount(1);
  // As a person types it off the desktop: in lower case, with a space in the middle.
  await screen.locator("input[name='code']").fill(`${code.slice(0, 4)} ${code.slice(4)}`.toLowerCase());
  await screen.locator("form[data-action='pair'] button[type='submit']").click();
  // A right code waits for PAIR (D15), with the name the gateway gave it.
  await expect(screen.locator("[data-step='asked']")).toContainText(name);
  const ask = await engine.answerAsk(true);
  expect(ask.name).toBe(name);
  await expect(page.locator("[data-hud]")).toBeVisible();
  await expect(screen).toHaveCount(0);
}

/** The device's stored token. */
function tokenOf(page: Page): Promise<string | null> {
  return page.evaluate((key) => window.localStorage.getItem(key), TOKEN_KEY);
}

/** The device named `name` in the newest snapshot. */
function deviceId(name: string): string {
  const device = engine.snapshot?.gateway.devices.find((candidate) => candidate.name === name);
  if (!device) {
    throw new Error(`no device ${name}: ${JSON.stringify(engine.snapshot?.gateway.devices)}`);
  }
  return device.id;
}

type RawResult = { close: number | null; reason: string; replies: { req?: string; ok?: boolean; rev?: number; error?: { code: string } }[] };

/**
 * A second socket from inside `page` (so the browser sends the page's own Origin): `first` as the
 * first message, then, once a snapshot came, each of `requests`; resolves once each has its reply,
 * or the socket closed, or 10 s passed.
 */
function rawSocket(page: Page, first: object, requests: object[]): Promise<RawResult> {
  return page.evaluate(
    ({ first, requests }) =>
      new Promise<RawResult>((done) => {
        const socket = new WebSocket(`ws://${location.host}/ws`);
        const replies: RawResult["replies"] = [];
        let sent = false;
        const finish = (close: number | null, reason = "") => done({ close, reason, replies });
        const timer = setTimeout(() => {
          socket.close();
          finish(null, "timed out");
        }, 10_000);
        socket.onopen = () => socket.send(JSON.stringify(first));
        socket.onmessage = (event) => {
          const frame = JSON.parse(String(event.data));
          if (frame.type === "snapshot" && !sent) {
            sent = true;
            for (const request of requests) socket.send(JSON.stringify(request));
          } else if (frame.type === "reply") {
            replies.push(frame);
            if (replies.length === requests.length) {
              clearTimeout(timer);
              socket.close();
              finish(null);
            }
          }
        };
        socket.onclose = (event) => {
          clearTimeout(timer);
          finish(event.code, event.reason);
        };
      }),
    { first, requests },
  );
}

/** Selects an Item's hex, so its panel and its cards show. */
async function select(page: Page, item: string): Promise<void> {
  const hex = page.locator(`[data-testid='hex-${item}']`);
  if ((await hex.getAttribute("aria-pressed")) !== "true") {
    await hex.click();
  }
  await expect(hex).toHaveAttribute("aria-pressed", "true");
}

test.describe.configure({ mode: "serial" });

test.beforeAll(async ({ browser }) => {
  browserRef = browser;
  site = await makeSite();
  engine = await Engine.start(site);
  await engine.listen();
  laptop = await newTab(LAPTOP, LAPTOP_AGENT);
  phone = await newTab(PHONE, PHONE_AGENT);
});

/** Whether a case failed: the site's folder, with the engine's log, is then kept for the reader. */
let failed = false;

test.afterEach(async () => {
  const testInfo = test.info();
  if (testInfo.status !== testInfo.expectedStatus && site) {
    failed = true;
    // The first failure's engine log, in the run's output (CI's too), and as an attachment.
    const tail = engineLogTail(site);
    console.error(`--- the engine's stderr, last lines (${site.log}) ---\n${tail}`);
    await testInfo.attach("engine.log (tail)", { body: tail, contentType: "text/plain" });
  }
});

test.afterAll(async () => {
  for (const context of contexts) await context.close();
  if (engine?.running) await engine.close();
  if (site) removeSite(site, { keep: failed });
});

test("the gateway serves the built HUD with its CSP, nosniff and no-cache on /", async ({ request }) => {
  const page = await request.get(`${base()}/`);
  expect(page.status()).toBe(200);
  const headers = page.headers();
  const csp = headers["content-security-policy"] ?? "";
  for (const directive of ["default-src 'self'", "img-src 'self' blob:", "connect-src 'self'", "style-src 'self'", "frame-ancestors 'none'"]) {
    expect(csp).toContain(directive);
  }
  // The Tauri config's IPC sources are not the gateway's.
  expect(csp).not.toContain("ipc:");
  expect(headers["x-content-type-options"]).toBe("nosniff");
  expect(headers["cache-control"]).toBe("no-cache");

  const script = /src="(\/assets\/[^"]+\.js)"/.exec(await page.text())?.[1];
  expect(script).toBeDefined();
  const asset = await request.get(`${base()}${script}`);
  expect(asset.status()).toBe(200);
  expect(asset.headers()["cache-control"]).toContain("immutable");
  expect(asset.headers()["x-content-type-options"]).toBe("nosniff");
});

test("the laptop pairs with the code and PAIR, and sees the HUD", async () => {
  await pairAs(laptop, LAPTOP);
  expect(await tokenOf(laptop)).toMatch(/^[0-9a-f]{64}$/);
  await engine.waitFor((snapshot) => snapshot.gateway.devices.some((device) => device.name === LAPTOP), "the laptop paired");
  // Its open tab holds a socket: the desktop's snapshot says it is connected now.
  await engine.waitFor((snapshot) => snapshot.gateway.devices.some((device) => device.name === LAPTOP && device.connected), "the laptop connected now");
});

test("a second device pairs in its own browser profile", async () => {
  await pairAs(phone, PHONE);
  expect(await tokenOf(phone)).not.toBe(await tokenOf(laptop));
  await engine.waitFor((snapshot) => snapshot.gateway.devices.length === 2, "two devices");
  await engine.waitFor((snapshot) => snapshot.gateway.devices.every((device) => device.connected), "both devices connected now");
});

test("an Allow from the laptop relays, marked remote, and both tabs see it", async () => {
  const permission = await runToPermission(engine);

  for (const page of [laptop, phone]) await select(page, "acme-demo-17");
  const card = laptop.locator(`[data-testid='question-${permission}']`);
  await expect(card).toBeVisible({ timeout: 30_000 });
  await card.locator("[data-action='approve'][data-decision='allow']").click();

  const line = `allowed: ${COMMAND} (remote: ${LAPTOP})`;
  const relayed = await engine.waitFor(
    (snapshot) => Object.values(snapshot.state.items["acme-demo-17"]?.history ?? {}).includes(line),
    "the remote Allow's history line",
    60_000,
  );
  // The doc on stdout carries the device's name as `via`, stamped by the gateway.
  const approval = relayed.inbox.find((doc) => doc.kind === "approval" && doc.question === permission);
  expect(approval?.via).toBe(LAPTOP);
  expect(approval?.doneAt).not.toBeNull();

  // Both tabs got the change: the line in the Item's history. (The decided card, which names the
  // device too, goes at gh-17's next turn, which the fake plays at once: not asserted here.)
  for (const page of [laptop, phone]) {
    await expect(page.getByLabel("History", { exact: true })).toContainText(line);
  }
});

test("Settings on a remote tab: Hosts and Gateway read-only, Rescan kept, Repositories editable, and a hosts.set refused at rev 0", async () => {
  await laptop.locator("[data-action='open-settings']").click();
  // Settings shows one section at a time: each is opened by its row in the rail (the laptop is wide).
  const openSection = (id: string) => laptop.locator(`[data-part='settings-dialog'] [data-action='open-section'][data-section='${id}']`).click();
  for (const [row, section] of [["remote", "gateway"], ["hosts", "hosts"]] as const) {
    await openSection(row);
    await expect(laptop.locator(`[data-part='${section}'] [data-part='read-only']`)).toBeVisible();
    if (section === "gateway") {
      // Both tabs hold a socket: each device reads connected now, and no Pair a device on a remote tab.
      const gateway = laptop.locator("[data-part='gateway']");
      for (const name of [LAPTOP, PHONE]) {
        await expect(gateway.locator(`[data-device='${name}'] [data-part='connected-now']`)).toBeVisible();
      }
      await expect(gateway.locator("[data-action='open-pair']")).toHaveCount(0);
    }
  }
  const hosts = laptop.locator("[data-part='hosts']");
  // A card's edits live in its body: open the first host's card, so their absence is no shut card's.
  const toggle = hosts.locator("[data-host] [data-action='toggle-host']").first();
  if ((await toggle.getAttribute("aria-expanded")) !== "true") {
    await toggle.click();
  }
  await expect(toggle).toHaveAttribute("aria-expanded", "true");
  const card = hosts.locator("[data-host]").first();
  await expect(card.locator("dt", { hasText: "claude path" })).toBeVisible();
  // What changes the hosts is left out, not disabled; what the engine allows from anywhere stays.
  for (const control of ["add-root", "remove-root", "move-host", "remove-host", "open-add-ssh", "test-ssh", "add-ssh", "add-distro"]) {
    await expect(hosts.locator(`[data-action='${control}']`)).toHaveCount(0);
  }
  await expect(card.locator("input")).toHaveCount(0);
  await expect(hosts.locator("[data-part='add-ssh']")).toHaveCount(0);
  await expect(hosts.locator("[data-action='rescan-host']").first()).toBeEnabled();
  await expect(hosts.locator("[data-action='rescan-all']")).toBeEnabled();
  // The repositories' settings are a remote client's to change: no lock, their options live.
  await openSection("repositories");
  const repositories = laptop.locator("[data-part='repositories']");
  await expect(repositories.locator("[data-part='read-only']")).toHaveCount(0);
  await expect(repositories.locator("[role='radio']").first()).toBeEnabled();
  await laptop.keyboard.press("Escape");

  const token = await tokenOf(laptop);
  const raw = await rawSocket(laptop, { token, protocol: PROTOCOL }, [{ type: "hosts.set", req: "hosts-1", hosts: [] }]);
  expect(raw.close).toBeNull();
  expect(raw.replies).toEqual([expect.objectContaining({ req: "hosts-1", ok: false, rev: 0, error: expect.objectContaining({ code: "invalid" }) })]);
});

test("a restarted engine: the tab reconnects with its token, no pairing, and its sends still land", async () => {
  const token = await tokenOf(laptop);
  await engine.kill();
  engine = await Engine.start(site);
  // The toggle is stored: the new engine listens on the same port with no `gateway.set`.
  await engine.listening();

  // The new engine's lower `rev` is not read as stale: its snapshot shows, and a send lands. The
  // tab's back-off (0.5, 1, 2, 5 s …) may bring it back after the default wait on a slow runner.
  // The tab's send: a repository rule applied from Settings (the Stop button went with the `stop`
  // command in user-flow P3 Task 1).
  await laptop.locator("[data-action='open-settings']").click({ timeout: 30_000 });
  await laptop.locator("[data-part='settings-dialog'] [data-action='open-section'][data-section='repositories']").click();
  // The Worker ceiling, on the repository's Models tab: a remote tab may lower it (user-flow P4 moved the five rules
  // into the flows).
  await laptop.locator("[data-part='settings-dialog'] [data-repo-page-tab='models']").click();
  await laptop.locator("[data-part='settings-dialog'] [role='radiogroup'][data-setting='workerCeiling']").getByRole("radio", { name: "opus, medium" }).click();
  await laptop.locator("[data-part='apply-bar'] [data-action='apply-settings']").click();
  await engine.waitFor(
    (snapshot) => snapshot.inbox.some((doc) => doc.kind === "repoSettings" && "workerCeiling" in doc && doc.workerCeiling === "c3/medium" && doc.doneAt !== null),
    "the tab's repoSettings doc taken by the new engine",
  );
  await laptop.keyboard.press("Escape");

  // Only now, with the tab's send on the new engine: it got there on its own token.
  await expect(laptop.locator("[data-testid='engine-status']")).toHaveCount(0);
  await expect(laptop.locator("[data-view='pair']")).toHaveCount(0);
  expect(await tokenOf(laptop)).toBe(token);
});

test("the toggle off and on again: both tabs lose the gateway (1001), come back on their tokens, no pairing", async () => {
  const tokens = await Promise.all([tokenOf(laptop), tokenOf(phone)]);
  const off = await engine.call({ type: "gateway.set", enabled: false, port: site.port });
  expect(off.ok).toBe(true);
  await engine.waitFor(({ gateway }) => !gateway.enabled && !gateway.listening, "the gateway off");
  // Each tab saw its socket close: the engine banner stays while nothing listens.
  for (const page of [laptop, phone]) {
    await expect(page.locator("[data-testid='engine-status']")).toBeVisible();
  }

  await engine.listen();
  for (const page of [laptop, phone]) {
    await expect(page.locator("[data-testid='engine-status']")).toHaveCount(0, { timeout: 30_000 });
    await expect(page.locator("[data-view='pair']")).toHaveCount(0);
  }
  expect(await Promise.all([tokenOf(laptop), tokenOf(phone)])).toEqual(tokens);
  expect(engine.snapshot?.gateway.devices.map((device) => device.name).sort()).toEqual([LAPTOP, PHONE].sort());
});

test("a revoke closes the laptop's tab onto the pair screen at once; the phone stays", async () => {
  const reply = await engine.call({ type: "gateway.revoke", device: deviceId(LAPTOP) });
  expect(reply.ok).toBe(true);

  await expect(laptop.locator("[data-view='pair']")).toBeVisible({ timeout: 3_000 });
  expect(await tokenOf(laptop)).toBeNull();
  await expect(phone.locator("[data-hud]")).toBeVisible();
  await expect(phone.locator("[data-view='pair']")).toHaveCount(0);
});

test("an old tab's protocol is closed 4400, and the engine runs on", async () => {
  const token = await tokenOf(phone);
  const old = await rawSocket(phone, { token, protocol: PROTOCOL - 1 }, []);
  expect(old.close).toBe(4400);

  expect(engine.running).toBe(true);
  const reply = await engine.call({ type: "gateway.pair" });
  expect(reply.ok).toBe(true);
  // The phone's own socket is untouched.
  await expect(phone.locator("[data-view='pair']")).toHaveCount(0);
});

test("no CSP violation in either tab through the flow, and a blob: image loads", async () => {
  const width = await phone.evaluate(async (pixel) => {
    const bytes = Uint8Array.from(atob(pixel), (char) => char.charCodeAt(0));
    const url = URL.createObjectURL(new Blob([bytes], { type: "image/png" }));
    const image = new Image();
    return new Promise<number>((done) => {
      image.onload = () => done(image.naturalWidth);
      image.onerror = () => done(-1);
      image.src = url;
    });
  }, PIXEL);
  expect(width).toBe(1);
  expect(problems).toEqual([]);
});

test("a device whose last tab closed is no longer connected now; its pairing stays", async () => {
  await engine.waitFor((snapshot) => snapshot.gateway.devices.some((device) => device.name === PHONE && device.connected), "the phone connected now");
  await phone.close();
  await engine.waitFor(
    (snapshot) => snapshot.gateway.devices.some((device) => device.name === PHONE && !device.connected),
    "the phone no longer connected once its tab closed",
  );
});
