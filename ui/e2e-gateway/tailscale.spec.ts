// The Remote HUD end to end on the fake Tailscale (user-flow P6 Task 14, D16): a real engine turned
// on with `remote.on`, the fake's proxy in front of its Tailscale-only channel (the Unix socket, D1),
// and Chromium as devices of the tailnet. Each browser profile reaches the proxy at the fake DNS name
// and names its Tailscale user and its address through the fake's `X-Fake-Tailnet-*` headers. One
// engine for the file's first cases, so they run in order, each on what the one before left.
import { randomBytes } from "node:crypto";
import { request as httpRequest } from "node:http";
import { join } from "node:path";
import { expect, test, type Browser, type BrowserContext, type Page } from "@playwright/test";
import {
  DESKTOP_IP,
  Engine,
  engineLogTail,
  makeSite,
  PROTOCOL,
  removeSite,
  changeTailnet,
  tailnetBase,
  tailnetState,
  tailscale,
  tailscaleCalls,
  TAILNET_HOST,
  TAILNET_LOGIN,
  type Site,
} from "./engine.ts";

/** Where the transport keeps the device's token (`ui/src/transport/web.ts`). */
const TOKEN_KEY = "jarvisHud.gatewayToken";
/** Another Tailscale user of the tailnet. */
const OTHER_LOGIN = "other@example.invalid";

/** Browsers as their `User-Agent` names them (the device's name comes from it, D6). */
const IPHONE = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1";
const MAC_CHROME = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const ANDROID_CHROME = "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36";
const IPAD = "Mozilla/5.0 (iPad; CPU OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1";

/** The user's own serve handler beside Jarvis's, on the same HTTPS port (Review Focus 2). */
const USER_PATH = "/notes";
const USER_TARGET = "http://127.0.0.1:9";

/** The socket is Unix only: on Windows the channel is loopback and nothing pairs by itself (D2). */
const NO_SOCKET = process.platform === "win32";

let browserRef: Browser;
let site: Site;
let engine: Engine;
let phone: Page;
let laptop: Page;
const contexts: BrowserContext[] = [];
/** Every CSP violation and uncaught page error any tab saw, with the tab's name. */
const problems: string[] = [];

type Device = { name: string; userAgent: string; login: string | null; source: string; phone?: boolean };

/**
 * A tab of a device of the tailnet in a fresh browser profile, watched for CSP violations: every
 * request it sends (the WebSocket's upgrade too) tells the fake proxy its Tailscale user and its
 * address, as Tailscale's serve knows them.
 */
async function tailnetTab({ name, userAgent, login, source, phone: small = false }: Device): Promise<Page> {
  const headers: Record<string, string> = { "X-Fake-Tailnet-Source": source };
  if (login !== null) headers["X-Fake-Tailnet-Login"] = login;
  const made = await browserRef.newContext({
    viewport: small ? { width: 390, height: 844 } : { width: 1440, height: 900 },
    userAgent,
    timezoneId: "UTC",
    extraHTTPHeaders: headers,
  });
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

/** The device's stored token. */
function tokenOf(page: Page): Promise<string | null> {
  return page.evaluate((key) => window.localStorage.getItem(key), TOKEN_KEY);
}

/** The paired devices' names and how each paired, in the newest snapshot. */
function devices(): { name: string; pairedBy: string }[] {
  return (engine.snapshot?.gateway.devices ?? []).map(({ name, pairedBy }) => ({ name, pairedBy }));
}

/** Waits until the tab shows the pair screen's code field: its join was refused (`4403 not by itself`). */
async function refusedToCodeField(page: Page): Promise<void> {
  const screen = page.locator("[data-view='pair']");
  await expect(screen.locator("input[name='code']")).toBeVisible();
  await expect(page.locator("[data-hud]")).toHaveCount(0);
}

type Raw = { close: number | null; reason: string; text: string[] };

/**
 * A WebSocket client with no browser: the upgrade with `headers` on TCP (`port`) or on the Unix
 * socket (`socketPath`), `first` sent as its first message, then every frame read until the gateway
 * closes it or 10 s pass. A forger needs no browser, so its headers are whatever it likes.
 */
function rawSocket(target: { port: number } | { socketPath: string }, headers: Record<string, string>, first: object): Promise<Raw> {
  return new Promise((done, fail) => {
    const upgrade = httpRequest({
      ...("port" in target ? { host: "127.0.0.1", port: target.port } : { socketPath: target.socketPath }),
      path: "/ws",
      headers: {
        ...headers,
        Connection: "Upgrade",
        Upgrade: "websocket",
        "Sec-WebSocket-Version": "13",
        "Sec-WebSocket-Key": randomBytes(16).toString("base64"),
      },
    });
    upgrade.on("response", (response) => fail(new Error(`no upgrade: ${response.statusCode}`)));
    upgrade.on("error", fail);
    upgrade.on("upgrade", (_response, socket, head) => {
      const text: string[] = [];
      let buffer = Buffer.from(head);
      const timer = setTimeout(() => {
        socket.destroy();
        done({ close: null, reason: "timed out", text });
      }, 10_000);
      // A client's frame is masked (RFC 6455 §5.3): one text frame, its length under 126.
      const payload = Buffer.from(JSON.stringify(first));
      const mask = randomBytes(4);
      socket.write(Buffer.concat([Buffer.from([0x81, 0x80 | payload.length]), mask, payload.map((byte, at) => byte ^ mask[at % 4]!)]));
      socket.on("data", (chunk: Buffer) => {
        buffer = Buffer.concat([buffer, chunk]);
        // The gateway's frames are not masked; a length of 126 or 127 takes 2 or 8 more bytes.
        while (buffer.length >= 2) {
          const opcode = buffer[0]! & 0x0f;
          let length = buffer[1]! & 0x7f;
          let start = 2;
          if (length === 126) {
            length = buffer.readUInt16BE(2);
            start = 4;
          } else if (length === 127) {
            length = Number(buffer.readBigUInt64BE(2));
            start = 10;
          }
          if (buffer.length < start + length) return;
          const body = buffer.subarray(start, start + length);
          buffer = buffer.subarray(start + length);
          if (opcode === 0x1) {
            text.push(body.toString("utf8"));
          } else if (opcode === 0x8) {
            clearTimeout(timer);
            socket.destroy();
            done({ close: body.length >= 2 ? body.readUInt16BE(0) : null, reason: body.subarray(2).toString("utf8"), text });
            return;
          }
        }
      });
    });
    upgrade.end();
  });
}

test.describe.configure({ mode: "serial" });

test.beforeAll(async ({ browser }) => {
  browserRef = browser;
  site = await makeSite();
  // The user's own handler on Jarvis's HTTPS port, at another path, made as the user makes it.
  tailscale(site, ["serve", "--bg", "--https=443", `--set-path=${USER_PATH}`, USER_TARGET]);
  engine = await Engine.start(site);
  await engine.remoteOn();
});

/** Whether a case failed: the site's folder, with the engine's log, is then kept for the reader. */
let failed = false;

test.afterEach(async () => {
  const testInfo = test.info();
  if (testInfo.status !== testInfo.expectedStatus && site) {
    failed = true;
    const tail = engineLogTail(site);
    console.error(`--- the engine's stderr, last lines (${site.log}) ---\n${tail}`);
    await testInfo.attach("engine.log (tail)", { body: tail, contentType: "text/plain" });
  }
});

test.afterAll(async () => {
  for (const context of contexts) await context.close();
  if (engine?.running) await engine.close();
  // The fake's state file goes in any case, so its proxy ends with the run.
  if (site) removeSite(site, { keep: failed });
});

test("the_phone_of_the_desktops_user_opens_the_hud_with_no_code", async () => {
  test.skip(NO_SOCKET, "the Tailscale-only channel is a Unix socket");
  expect(engine.snapshot?.gateway.channel).toBe("socket");
  phone = await tailnetTab({ name: "phone", userAgent: IPHONE, login: TAILNET_LOGIN, source: "100.64.0.2", phone: true });

  await phone.goto(`${tailnetBase(site)}/`);

  await expect(phone.locator("[data-hud]")).toBeVisible();
  await expect(phone.locator("[data-view='pair']")).toHaveCount(0);
  expect(await tokenOf(phone)).toMatch(/^[0-9a-f]{64}$/);
  await engine.waitFor(({ gateway }) => gateway.devices.some((device) => device.pairedBy === "itself" && device.connected), "the phone paired by itself");
  expect(devices()).toEqual([{ name: "Safari on iPhone", pairedBy: "itself" }]);
});

test("a_raw_client_with_a_forged_login_pairs_nothing_on_tcp_or_the_socket", async () => {
  test.skip(NO_SOCKET, "the Tailscale-only channel is a Unix socket");
  const before = devices();
  const forged = { "Tailscale-User-Login": TAILNET_LOGIN, "X-Forwarded-For": "100.64.0.2", "User-Agent": IPHONE };

  // On the loopback port the headers are not even read (Review Focus 1).
  const tcp = await rawSocket({ port: site.port }, { ...forged, Origin: `http://127.0.0.1:${site.port}` }, { join: true, protocol: PROTOCOL });
  // On the socket, a process of the user's own uid is not Tailscale's (D1), whatever it sends.
  const socket = await rawSocket(
    { socketPath: join(site.data, "remote", "gateway.sock") },
    { ...forged, Host: TAILNET_HOST, Origin: `https://${TAILNET_HOST}`, "X-Forwarded-Host": TAILNET_HOST },
    { join: true, protocol: PROTOCOL },
  );

  for (const raw of [tcp, socket]) {
    expect(raw).toEqual({ close: 4403, reason: "not by itself", text: [] });
  }
  expect(devices()).toEqual(before);
});

test("a_request_from_the_desktops_own_address_pairs_nothing", async () => {
  test.skip(NO_SOCKET, "the Tailscale-only channel is a Unix socket");
  const before = devices();
  // The desktop's own browser through its own serve address: the right user, but no other device (D3).
  const desk = await tailnetTab({ name: "desk", userAgent: MAC_CHROME, login: TAILNET_LOGIN, source: DESKTOP_IP });

  await desk.goto(`${tailnetBase(site)}/`);

  await refusedToCodeField(desk);
  expect(devices()).toEqual(before);
});

test("another_users_laptop_scans_the_code_and_waits_for_pair", async () => {
  test.skip(NO_SOCKET, "the Tailscale-only channel is a Unix socket");
  const { code, url } = await engine.pair();
  // The QR code's address: the code in the fragment, which no request carries (D5).
  expect(url).toBe(`https://${TAILNET_HOST}/#pair=${code}`);
  laptop = await tailnetTab({ name: "laptop", userAgent: MAC_CHROME, login: OTHER_LOGIN, source: "100.64.0.3" });

  await laptop.goto(`${tailnetBase(site)}/#pair=${code}`);

  // Another user does not pair by itself: the pair screen offers the scanned code.
  const scanned = laptop.locator("[data-view='pair'] [data-step='scanned']");
  await expect(scanned).toBeVisible();
  expect(new URL(laptop.url()).hash).toBe("");
  await scanned.locator("[data-action='pair-scanned']").click();
  const asked = laptop.locator("[data-view='pair'] [data-step='asked']");
  await expect(asked).toBeVisible();
  await expect(asked).toContainText("Chrome on Mac");
  const waiting = await engine.waitFor(({ gateway }) => gateway.asks.length === 1, "the laptop's ask");
  expect(waiting.gateway.asks.map(({ name }) => name)).toEqual(["Chrome on Mac"]);
  expect(JSON.stringify(waiting)).not.toContain(code);
});

test("pair_on_the_paired_phone_lets_the_laptop_in", async () => {
  test.skip(NO_SOCKET, "the Tailscale-only channel is a Unix socket");
  // The PAIR card shows on the phone paired by itself (D4), which may press PAIR.
  const card = phone.locator("[data-part='pair-card']");
  await expect(card).toBeVisible();
  await expect(card).toContainText("Chrome on Mac");

  await card.locator("[data-action='pair']").click();

  await expect(laptop.locator("[data-hud]")).toBeVisible();
  await expect(laptop.locator("[data-view='pair']")).toHaveCount(0);
  expect(await tokenOf(laptop)).toMatch(/^[0-9a-f]{64}$/);
  await engine.waitFor(({ gateway }) => gateway.asks.length === 0 && gateway.devices.length === 2, "the laptop paired");
  expect(devices()).toEqual([
    { name: "Safari on iPhone", pairedBy: "itself" },
    { name: "Chrome on Mac", pairedBy: "code" },
  ]);
  await expect(card).toHaveCount(0);
});

test("deny_on_the_desktop_closes_the_laptops_ask", async () => {
  test.skip(NO_SOCKET, "the Tailscale-only channel is a Unix socket");
  const { code } = await engine.pair();
  const other = await tailnetTab({ name: "other laptop", userAgent: ANDROID_CHROME, login: OTHER_LOGIN, source: "100.64.0.4" });
  await other.goto(`${tailnetBase(site)}/#pair=${code}`);
  await other.locator("[data-action='pair-scanned']").click();
  await expect(other.locator("[data-step='asked']")).toBeVisible();

  await engine.answerAsk(false);

  const ended = other.locator("[data-view='pair'] [data-step='ended']");
  await expect(ended).toBeVisible();
  await expect(ended.locator("[data-action='try-again']")).toBeVisible();
  await engine.waitFor(({ gateway }) => gateway.asks.length === 0, "the ask ended");
  expect(devices()).toHaveLength(2);
  expect(await tokenOf(other)).toBeNull();
});

test("a_tagged_desktop_pairs_nothing_by_itself", async () => {
  test.skip(NO_SOCKET, "the Tailscale-only channel is a Unix socket");
  // The user tags the desktop's node: each join reads the status afresh (Review Focus 3).
  changeTailnet(site, (state) => {
    state.tagged = true;
  });
  try {
    const tablet = await tailnetTab({ name: "tablet", userAgent: IPAD, login: TAILNET_LOGIN, source: "100.64.0.5" });

    await tablet.goto(`${tailnetBase(site)}/`);

    await refusedToCodeField(tablet);
    expect(devices()).toHaveLength(2);
  } finally {
    changeTailnet(site, (state) => {
      state.tagged = false;
    });
  }
});

test("turn_off_removes_jarvis_handler_and_keeps_the_users_other_handler", async () => {
  test.skip(NO_SOCKET, "the Tailscale-only channel is a Unix socket");
  const calls = tailscaleCalls(site).length;

  const off = await engine.call({ type: "remote.off" });

  expect(off.ok).toBe(true);
  await engine.waitFor(({ gateway }) => !gateway.listening && gateway.tailscale.serve.kind !== "on", "the Remote HUD off");
  // Only Jarvis's path went; the user's handler on the same port stays (Review Focus 2).
  expect(tailnetState(site).handlers).toEqual({ "443": { [USER_PATH]: USER_TARGET } });
  const offs = tailscaleCalls(site)
    .slice(calls)
    .filter((argv) => argv.includes("off"));
  expect(offs).toEqual([["serve", "--https=443", "--set-path=/", "off"]]);
  expect(tailscaleCalls(site).flat()).not.toContain("reset");
  // The paired devices stay paired; their tabs lost the gateway.
  expect(devices()).toHaveLength(2);
  await expect(phone.locator("[data-testid='engine-status']")).toBeVisible();
});

test("no_csp_violation_through_the_flow", () => {
  expect(problems).toEqual([]);
});

test("a_p5_store_with_paired_devices_reconnects_on_their_tokens", async () => {
  // Review Focus 5: a P5 store (schema 10) with a device paired with a code, the gateway on. The
  // tab keeps its token from P5 and reconnects on it, with no pairing.
  const token = "5a".repeat(32);
  const p5 = await makeSite({ p5Devices: [{ id: "00000000000000a1", name: "My phone", token }] });
  let p5Engine: Engine | null = null;
  let kept = false;
  try {
    p5Engine = await Engine.start(p5);
    await p5Engine.listening();
    expect(p5Engine.snapshot?.gateway.devices).toEqual([expect.objectContaining({ id: "00000000000000a1", name: "My phone", pairedBy: "code" })]);
    const context = await browserRef.newContext({ viewport: { width: 1440, height: 900 }, timezoneId: "UTC" });
    contexts.push(context);
    // The token P5 stored, once: a reload must find what the page itself kept.
    await context.addInitScript(([key, value]) => {
      if (window.sessionStorage.getItem("seeded") === null) {
        window.sessionStorage.setItem("seeded", "1");
        window.localStorage.setItem(key!, value!);
      }
    }, [TOKEN_KEY, token]);
    const tab = await context.newPage();
    await tab.goto(`http://127.0.0.1:${p5.port}/`);
    await expect(tab.locator("[data-hud]")).toBeVisible();

    // A tab still on the old page speaks protocol 11: the gateway closes it 4400 (Review Focus 5).
    const old = await tab.evaluate(
      ([value, protocol]) =>
        new Promise<number | null>((done) => {
          const socket = new WebSocket(`ws://${location.host}/ws`);
          const timer = setTimeout(() => done(null), 10_000);
          socket.onopen = () => socket.send(JSON.stringify({ token: value, protocol }));
          socket.onclose = (event) => {
            clearTimeout(timer);
            done(event.code);
          };
        }),
      [token, PROTOCOL - 1] as const,
    );
    expect(old).toBe(4400);
    // Its reload brings the new HUD, on the same token, with no pairing.
    await tab.reload();

    await expect(tab.locator("[data-hud]")).toBeVisible();
    await expect(tab.locator("[data-view='pair']")).toHaveCount(0);
    expect(await tokenOf(tab)).toBe(token);
    await p5Engine.waitFor(({ gateway }) => gateway.devices.some((device) => device.name === "My phone" && device.connected), "the P5 device connected");
    expect(p5Engine.snapshot?.gateway.devices.map(({ id }) => id)).toEqual(["00000000000000a1"]);
  } catch (error) {
    kept = true;
    console.error(`--- the P5 engine's stderr (${p5.log}) ---\n${engineLogTail(p5)}`);
    throw error;
  } finally {
    if (p5Engine?.running) await p5Engine.close();
    removeSite(p5, { keep: kept });
  }
});
