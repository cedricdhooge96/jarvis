// The improvements of phase 3c (issue #20) in the real app, on WebKitGTK: the tooltip, the
// header's sound and bell, the image viewer, the QA card's grid and the scroll areas, by real
// pointer and key input through WebDriver. Each part saves a screenshot for the look
// (`JARVIS_E2E_SHOTS`, else `target/e2e-app/improvements/`) and prints what it measured.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { dataDir, hud, select, shot as saveShot, waitAtRest, waitInPage, waitUntil } from "../support.mjs";

/** Saves a screenshot of the window as `<name>.png` (`JARVIS_E2E_SHOTS`, else `target/e2e-app/improvements/`). */
const shot = (name) => saveShot("improvements", name);

/** Prints a measure for the report. */
function note(what, value) {
  console.log(`[improvements] ${what}: ${JSON.stringify(value)}`);
}

/** A mouse: the tip opens for `pointerType: "mouse"` only. */
function mouse() {
  return browser.action("pointer", { parameters: { pointerType: "mouse" } });
}

/** Moves the mouse onto the middle of the element at `selector`. */
async function hover(selector) {
  await mouse().move({ origin: await $(selector) }).perform();
}

/** Moves the mouse to the window's point (`x`, `y`), away from any control. */
async function moveTo(x, y) {
  await mouse().move({ origin: "viewport", x, y }).perform();
}

/** A press and a release of the mouse's main button on the middle of the element at `selector`. */
async function press(selector) {
  await mouse().move({ origin: await $(selector) }).down({ button: 0 }).up({ button: 0 }).perform();
}

/**
 * The tip that says `text`, as the page shows it: whether it shows (`:popover-open` on the
 * popover path, not `hidden` on the fixed fallback), its box, the window's size, and whether
 * an ancestor could still trap a fixed box (a transform, a filter, a containment).
 */
function tipSaying(text) {
  return browser.execute((words) => {
    // Every card's paperclip has a tip of the same words: the one that shows, else the first.
    const all = [...document.querySelectorAll("[data-part=tooltip][role=tooltip]")].filter((each) => each.textContent === words);
    const tip = all.find((each) => (each.hasAttribute("popover") ? each.matches(":popover-open") : !each.hidden)) ?? all[0];
    if (!tip) {
      return null;
    }
    const popover = tip.hasAttribute("popover");
    const shown = popover ? tip.matches(":popover-open") : !tip.hidden;
    const box = tip.getBoundingClientRect();
    const traps = [];
    for (let at = tip.parentElement; at && at !== document.documentElement; at = at.parentElement) {
      const style = getComputedStyle(at);
      if (style.transform !== "none" || style.filter !== "none" || /paint|layout|strict|content/.test(style.contain)) {
        traps.push(at.tagName + (at.dataset.part ? `[${at.dataset.part}]` : ""));
      }
    }
    return {
      popover,
      shown,
      box: { left: box.left, top: box.top, right: box.right, bottom: box.bottom },
      window: { width: document.documentElement.clientWidth, height: document.documentElement.clientHeight },
      traps,
    };
  }, text);
}

/** Waits until the tip saying `text` shows (or hides, with `shown: false`); returns its look. */
async function waitForTip(text, shown = true) {
  return waitUntil(
    async () => {
      const tip = await tipSaying(text);
      return tip && tip.shown === shown && tip;
    },
    { message: `the tip "${text}" ${shown ? "shown" : "hidden"}` },
  );
}

/** The box lies whole inside the window. */
function expectInsideWindow({ box, window }) {
  expect(box.left).toBeGreaterThanOrEqual(0);
  expect(box.top).toBeGreaterThanOrEqual(0);
  expect(box.right).toBeLessThanOrEqual(window.width);
  expect(box.bottom).toBeLessThanOrEqual(window.height);
  expect(box.right - box.left).toBeGreaterThan(0);
}

/**
 * Waits until no scroll area of the page moves for 300 ms: a tip hides on any scroll (a
 * selection's smooth scroll to its hex or card included), so a hover during one shows nothing.
 */
function waitForScrollsAtRest() {
  let last = null;
  let since = Date.now();
  return waitUntil(
    async () => {
      const now = await browser.execute(() => JSON.stringify([...document.querySelectorAll("*")].filter((each) => each.scrollHeight > each.clientHeight).map((each) => each.scrollTop)));
      if (now !== last) {
        last = now;
        since = Date.now();
        return false;
      }
      return Date.now() - since >= 300;
    },
    { interval: 50, message: "every scroll area at rest" },
  );
}

/**
 * Waits until the hive's and the right column's bottom fades (`ScrollArea`) both show, or both do not,
 * as `shown` says; returns their painted opacities. WebKitGTK has the scroll-driven fade
 * (`FADE_BY_SCROLL`): the CSS follows the scroll, so no script flag (`data-more-below`) is ever set,
 * and the opacity is read as painted (a frame after the scroll at most).
 */
function waitForFades(shown, message) {
  return waitUntil(
    async () => {
      const fades = await browser.execute(() =>
        [document.querySelector("[data-testid=hive]"), document.querySelector("[data-part=right-column]")].map((scroller) => {
          const fade = scroller.parentElement.querySelector(":scope > [data-part=scroll-fade]");
          return { opacity: getComputedStyle(fade).opacity, flagged: fade.hasAttribute("data-more-below") };
        }),
      );
      return fades.every(({ opacity, flagged }) => opacity === (shown ? "1" : "0") && !flagged) && fades;
    },
    { message },
  );
}

/** Sends a `dev.apply` patch through the debug shell's `engine_send`, as the HUD sends a request. */
function devApply(patch) {
  return browser.execute(
    (body) =>
      window.__TAURI_INTERNALS__.invoke("engine_send", { request: { type: "dev.apply", req: `e2e-${Date.now()}`, patch: body } }).then(
        () => null,
        (error) => String(error),
      ),
    patch,
  );
}

describe("the improvements in the real app (phase 3c, Task 10)", () => {
  it("starts with sound on, and the player's own audio path at launch and on a press throws nothing (Risk B)", async () => {
    await hud();
    const sound = "[data-testid=sound]";
    // `on` from launch in the native window by the player's rule (`canAutoplay`), whatever its context does next.
    await expect($(sound)).toHaveAttribute("data-state", "on");
    await expect($(sound)).toHaveAttribute("aria-pressed", "true");
    // The header at rest, before any press or focus: sound, bell and Settings beside one another.
    await shot("header");
    // From here on, any error the page throws, rejects unhandled or logs to the console is caught.
    await browser.execute(() => {
      const caught = [];
      window.__e2eCaught = caught;
      window.addEventListener("error", (event) => caught.push(`error: ${event.message}`));
      window.addEventListener("unhandledrejection", (event) => caught.push(`unhandled rejection: ${event.reason}`));
      const logError = console.error.bind(console);
      console.error = (...args) => {
        caught.push(`console.error: ${args.join(" ")}`);
        logError(...args);
      };
    });
    // The player's own path, by the real pointer: mute, then on again, which resumes its context,
    // plays the chime and says "Audio engaged" (its clip, else the browser voice).
    await press(sound);
    await expect($(sound)).toHaveAttribute("data-state", "off");
    await press(sound);
    await expect($(sound)).toHaveAttribute("data-state", "on");
    await moveTo(600, 500);
    await new Promise((done) => setTimeout(done, 3000));
    await expect($(sound)).toHaveAttribute("data-state", "on");
    const caught = await browser.execute(() => window.__e2eCaught);
    note("errors the page threw or logged around the sound presses", caught);
    expect(caught).toEqual([]);

    // Measured apart, as the player resumes its own with no gesture before each line and suspends
    // it while nothing plays (its rest): a suspend or a resume that never settled would hold every
    // line it says. So: a resume, a suspend, and a resume again, each within 5 s.
    const audio = await browser.execute(async () => {
      const context = new AudioContext();
      const before = context.state;
      const settles = (call) =>
        Promise.race([
          call.then(
            () => "resolved",
            (error) => `rejected: ${error}`,
          ),
          new Promise((done) => setTimeout(() => done("no answer in 5 s"), 5000)),
        ]);
      const resumed = await settles(context.resume());
      const after = context.state;
      const suspended = await settles(context.suspend());
      const atRest = context.state;
      const resumedAgain = await settles(context.resume());
      const afterRest = context.state;
      // Whether this WebKitGTK decodes the recorded clips (MP4, AAC): if not, the player says each
      // line with the browser voice instead (its fallback). A fact of the machine's GStreamer, noted only.
      let clip;
      try {
        const clips = await (await fetch("clips.json")).json();
        const url = new URL(Object.values(clips)[0], new URL("clips.json", location.href)).href;
        const buffer = await context.decodeAudioData(await (await fetch(url)).arrayBuffer());
        clip = `decoded ${buffer.duration.toFixed(2)} s`;
      } catch (error) {
        clip = `not decoded: ${error}`;
      }
      await context.close();
      return { before, resumed, after, suspended, atRest, resumedAgain, afterRest, sampleRate: context.sampleRate, clip, voices: window.speechSynthesis ? window.speechSynthesis.getVoices().length : "no speechSynthesis" };
    });
    note("an audio context resumed, rested and resumed again with no gesture", audio);
    expect(audio.resumed).toBe("resolved");
    expect([audio.suspended, audio.atRest]).toEqual(["resolved", "suspended"]);
    expect([audio.resumedAgain, audio.afterRest]).toEqual(["resolved", "running"]);

    const log = join(dataDir(), "logs", "Jarvis.log");
    expect(existsSync(log)).toBe(true);
    const lines = readFileSync(log, "utf8").split("\n").filter(Boolean);
    expect(lines.length).toBeGreaterThan(0);
    const suspicious = lines.filter((line) => /\b(ERROR|panic)|audio|AudioContext|gstreamer|pulse/i.test(line));
    note(`the app's log: ${lines.length} lines; those about errors or audio`, suspicious);
    expect(suspicious.filter((line) => /\bERROR\b|panic/i.test(line))).toEqual([]);
  });

  it("shows the Settings gear's tip on hover and on Tab, whole inside the window; it hides on leave and on Escape", async () => {
    await hud();
    const path = await browser.execute(() => typeof HTMLElement.prototype.showPopover);
    note("typeof HTMLElement.prototype.showPopover", path);

    await waitAtRest("[data-testid=settings]");
    await hover("[data-testid=settings]");
    const hovered = await waitForTip("Settings");
    note("the gear's tip on hover", hovered);
    expectInsideWindow(hovered);
    expect(hovered.popover).toBe(path === "function");
    await shot("tip-settings-hover");

    await moveTo(600, 500);
    await waitForTip("Settings", false);

    // Tab from the page's start to the gear: the focus a key gave shows the tip.
    await browser.execute(() => document.activeElement?.blur());
    await waitUntil(
      async () => {
        await browser.keys(["Tab"]);
        return browser.execute(() => document.activeElement?.getAttribute("data-testid") === "settings");
      },
      { timeout: 15_000, message: "the focus on the gear by Tab" },
    );
    const focused = await waitForTip("Settings");
    expectInsideWindow(focused);
    await browser.keys(["Escape"]);
    await waitForTip("Settings", false);
    expect(await browser.execute(() => document.activeElement?.getAttribute("data-testid"))).toBe("settings");
  });

  it("shows the tip of a card's paperclip inside the scrolled Questions whole, over the scroll area (Review Focus 7)", async () => {
    await select("acme-demo-101");
    await waitInPage(() => document.querySelector("[data-part=question] [data-action=pick-files]") !== null, [], { message: "a card's paperclip" });
    // The last card's paperclip at the scroller's bottom edge, the column scrolled to it.
    const scrolled = await browser.execute(() => {
      const scroller = document.querySelector("[data-part=right-column]");
      const anchor = [...scroller.querySelectorAll("[data-action=pick-files]")].at(-1);
      const before = scroller.scrollTop;
      window.__questionsScrolled = false;
      scroller.addEventListener("scroll", () => (window.__questionsScrolled = true), { once: true });
      anchor.scrollIntoView({ block: "end" });
      return { id: anchor.id, moved: scroller.scrollTop !== before, scrollTop: scroller.scrollTop, scrollHeight: scroller.scrollHeight, clientHeight: scroller.clientHeight };
    });
    const clip = `[id="${scrolled.id}"]`;
    note("the Questions scroller, scrolled to the paperclip", scrolled);
    expect(scrolled.id).not.toBe("");
    expect(scrolled.scrollTop).toBeGreaterThan(0);
    // WebKitGTK sets `scrollTop` at once but may send the scroll's event a frame much later (about
    // 640 ms here): a hover before it shows the tip, and the late event then hides it (a tip hides
    // on any scroll). A still `scrollTop` cannot tell that event is still to come; so wait for it.
    if (scrolled.moved) {
      await waitInPage(() => window.__questionsScrolled === true, [], { message: "the Questions' scroll event" });
    }
    await waitAtRest("[data-part=right-column]");
    await waitForScrollsAtRest();
    await hover(clip);
    const tip = await waitForTip("Attach files").catch(async (error) => {
      const seen = await browser.execute((sel) => ({
        tips: [...document.querySelectorAll("[data-part=tooltip]")].map((each) => [each.textContent, each.matches(":popover-open")]),
        hovered: [...document.querySelectorAll(":hover")].map((each) => each.tagName + (each.id ? `#${each.id}` : "")).slice(-3),
        anchor: document.querySelector(sel)?.getBoundingClientRect().toJSON(),
        scrollTop: document.querySelector("[data-part=right-column]").scrollTop,
      }), clip);
      throw new Error(`${error.message}; ${JSON.stringify(seen)}`);
    });
    const scroller = await browser.execute(() => {
      const box = document.querySelector("[data-part=right-column]").getBoundingClientRect();
      return { left: box.left, top: box.top, right: box.right, bottom: box.bottom };
    });
    note("the paperclip's tip", tip);
    note("the Questions scroller's box", scroller);
    expectInsideWindow(tip);
    // Whole: shown in the top layer, or a fixed box no ancestor traps.
    expect(tip.traps).toEqual([]);
    await shot("tip-paperclip-in-scroller");
    await moveTo(600, 500);
    await waitForTip("Attach files", false);
  });

  it("puts sound and the bell beside Settings; the bell turns notifications off and on, and prefs.json says so", async () => {
    await hud();
    const order = await browser.execute(() => [...document.querySelector("[data-part=settings]").querySelectorAll("button[data-testid]")].map((button) => button.dataset.testid));
    expect(order).toEqual(["sound", "notifications", "settings"]);
    const bell = "[data-testid=notifications]";
    await expect($(bell)).toHaveAttribute("aria-pressed", "true");
    const prefs = join(dataDir(), "prefs.json");
    const stored = () => (existsSync(prefs) ? JSON.parse(readFileSync(prefs, "utf8")) : null);

    await press(bell);
    await expect($(bell)).toHaveAttribute("aria-pressed", "false");
    await expect($(bell)).toHaveAttribute("aria-label", "Notifications off: press to turn on");
    await waitUntil(() => stored()?.notifications === false, { message: "prefs.json saying notifications off" });
    expect(stored()).toEqual({ notifications: false });

    await press(bell);
    await expect($(bell)).toHaveAttribute("aria-pressed", "true");
    await expect($(bell)).toHaveAttribute("aria-label", "Notifications on: press to turn off");
    await waitUntil(() => stored()?.notifications === true, { message: "prefs.json saying notifications on" });
    expect(stored()).toEqual({ notifications: true });
    await moveTo(600, 500);
  });

  it("opens a picked image in the viewer inside the add dialog; Escape closes the viewer only, the focus back on the thumbnail", async () => {
    await press("[data-testid=hex-add]");
    await waitInPage(() => document.querySelector("[data-part=add-dialog]")?.open === true || document.querySelector("dialog[open] [data-part=add-attach]") !== null, [], {
      message: "the add dialog open",
    });
    // Board 4.1: the dialog opens on Paste links; the paperclip is Describe's (P3 Task 8), so its tab first.
    await (await $("[data-part=add-tabs]").$("button=Describe")).click();
    await waitInPage(() => document.querySelector("[data-part=file-input-add]") !== null, [], { message: "Describe's paperclip" });
    // No OS dialog under WebDriver: the picked file goes to the hidden input.
    await browser.execute(async () => {
      const canvas = document.createElement("canvas");
      canvas.width = 320;
      canvas.height = 200;
      const paint = canvas.getContext("2d");
      paint.fillStyle = "#3a6";
      paint.fillRect(0, 0, 320, 200);
      paint.fillStyle = "#fff";
      paint.fillRect(40, 40, 120, 60);
      const blob = await new Promise((done) => canvas.toBlob(done, "image/png"));
      const input = document.querySelector("[data-part=file-input-add]");
      const transfer = new DataTransfer();
      transfer.items.add(new File([blob], "screen.png", { type: "image/png" }));
      input.files = transfer.files;
      input.dispatchEvent(new Event("change", { bubbles: true }));
    });
    const thumbnail = "dialog[open] button[aria-label='View screen.png']";
    await $(thumbnail).waitForExist();
    await waitAtRest(thumbnail);
    // The thumbnail's tip over the modal add dialog: a popover shown after the dialog, so above it in the top layer.
    await hover(thumbnail);
    const overDialog = await waitForTip("View screen.png");
    note("the thumbnail's tip over the modal dialog", overDialog);
    expectInsideWindow(overDialog);
    expect(overDialog.traps).toEqual([]);
    await shot("tip-over-dialog");
    await press(thumbnail);
    await waitInPage(() => document.querySelector("[data-part=image-viewer]")?.open === true, [], { message: "the viewer open" });
    await shot("image-viewer");
    // Save hands the picked image's blob URL to the shell, which writes it into the download folder
    // (`shell/src/download.rs`; the session's own, `JARVIS_E2E_DOWNLOAD_DIR`): a PNG, whole.
    const saved = join(process.env.JARVIS_E2E_DOWNLOAD_DIR, "screen.png");
    expect(existsSync(saved)).toBe(false);
    await press("[data-part=image-viewer] [data-action=save-image]");
    const bytes = await waitUntil(() => existsSync(saved) && readFileSync(saved).length > 8 && readFileSync(saved), { message: `${saved} saved` });
    expect([...bytes.subarray(0, 8)]).toEqual([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

    await browser.keys(["Escape"]);
    await waitInPage(() => document.querySelector("[data-part=image-viewer]")?.open === false, [], { message: "the viewer closed" });
    const after = await browser.execute(() => ({
      openDialogs: [...document.querySelectorAll("dialog[open]")].map((dialog) => dialog.dataset.part ?? dialog.getAttribute("aria-labelledby")),
      focus: document.activeElement?.getAttribute("aria-label"),
    }));
    note("after Escape in the viewer", after);
    expect(after.openDialogs).toHaveLength(1);
    expect(after.focus).toBe("View screen.png");
    await browser.keys(["Escape"]);
    await waitInPage(() => document.querySelectorAll("dialog[open]").length === 0, [], { message: "the add dialog closed" });
  });

  it("lays the QA card's open test on one grid on WebKitGTK: the ring on the title's first line, the body on the title's left edge", async () => {
    await select("acme-demo-105");
    const card = "[data-testid='question-acme-demo-105-1']";
    await $(card).waitForExist();
    await browser.execute((sel) => document.querySelector(sel).scrollIntoView({ block: "start" }), card);
    await waitAtRest(card);
    const measured = await browser.execute((sel) => {
      const open = document.querySelector(`${sel} li[aria-current=step]`);
      const [dot, , title] = open.children;
      const titleLine = title.firstElementChild;
      const firstGlyph = (element) => {
        const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT, { acceptNode: (node) => (node.textContent.trim() ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_REJECT) });
        const text = walker.nextNode();
        const range = document.createRange();
        const at = text.textContent.search(/\S/);
        range.setStart(text, at);
        range.setEnd(text, at + 1);
        return range.getClientRects()[0];
      };
      const glyph = firstGlyph(titleLine);
      const ring = dot.getBoundingClientRect();
      const step = open.querySelector("ol li");
      const expected = [...open.querySelectorAll("p")].find((p) => /expected/i.test(p.textContent));
      const pass = open.querySelector("button[aria-pressed]");
      return {
        ringMiddle: (ring.top + ring.bottom) / 2,
        titleLineMiddle: (glyph.top + glyph.bottom) / 2,
        titleLeft: titleLine.getBoundingClientRect().left,
        titleGlyphLeft: glyph.left,
        stepTextLeft: step ? firstGlyph(step).left : null,
        expectedLeft: expected ? expected.getBoundingClientRect().left : null,
        passLeft: pass ? pass.getBoundingClientRect().left : null,
      };
    }, card);
    note("the QA card's open test", measured);
    await shot("qa-card");
    expect(Math.abs(measured.ringMiddle - measured.titleLineMiddle)).toBeLessThanOrEqual(2);
    for (const edge of [measured.stepTextLeft, measured.expectedLeft, measured.passLeft]) {
      expect(edge).not.toBeNull();
      expect(Math.abs(edge - measured.titleLeft)).toBeLessThanOrEqual(1);
    }
  });

  it("shows the hive's states and a MERGE? card in the real app, for the look (user-flow Task 21)", async () => {
    // A MERGE? ask on acme-demo-107 (in review, its PR approved): its cell says MERGE?, its card is board 6.1's.
    const id = "merge-acme-demo-107-7c1d9e3f5a2b";
    const merge = {
      kind: "choice",
      item: "acme-demo-107",
      question: "Merge #127?",
      recommended: "Merge now",
      evidence: "All checks pass on 7c1d9e3f5a2b. Method: squash.",
      options: ["Merge now", "Wait"],
      draft: null,
      merge: { pr: 127, url: "https://github.com/acme/demo/pull/127", head: "7c1d9e3f5a2b", method: "squash", files: 5, additions: 182, deletions: 12, checks: 12, approvedBy: ["reviewer-a"], onlyCheck: false },
      askedAt: "2026-10-30T09:58:00Z",
    };
    expect(await devApply({ questions: { [id]: merge } })).toBeNull();
    const cell = "[data-testid='hex-acme-demo-107']";
    await waitInPage((sel) => document.querySelector(sel)?.parentElement?.getAttribute("data-word") === "MERGE?", [cell], { message: "acme-demo-107 says MERGE?" });
    const words = await browser.execute(() => [...document.querySelectorAll(".cell[data-word]")].map((each) => each.getAttribute("data-word")));
    note("the hive's words", words);
    // The cell's flip to MERGE? (300 ms) ends first; the breath and the glows loop on.
    await waitAtRest("[data-testid=hive]");
    await shot("hive-states");

    await select("acme-demo-107");
    const card = `[data-testid='question-${id}']`;
    await $(card).waitForExist();
    await browser.execute((sel) => document.querySelector(sel).scrollIntoView({ block: "start" }), card);
    await waitForScrollsAtRest();
    const look = await browser.execute((sel) => {
      const article = document.querySelector(sel);
      return { border: getComputedStyle(article).borderTopColor, head: article.firstElementChild?.textContent, buttons: [...article.querySelectorAll("button")].map((button) => button.textContent) };
    }, card);
    note("the MERGE? card", look);
    await shot("merge-card");
    expect(look.border).toBe("rgb(91, 227, 154)");
    expect(look.head.startsWith("MERGE?")).toBe(true);
    expect(look.buttons).toEqual(expect.arrayContaining(["Merge", "Wait"]));

    // The next part measures the seeded Questions: the ask goes.
    expect(await devApply({ questions: { [id]: { __delete__: true } } })).toBeNull();
    await $(card).waitForExist({ reverse: true });
  });

  it("runs the hive and the Questions to the window's edges while they scroll; measures a card against the panel above it", async () => {
    // Thirty more Todo Items and four more Questions on acme-demo-101, so both columns scroll.
    const items = Object.fromEntries(
      Array.from({ length: 30 }, (_, index) => {
        const n = 300 + index;
        return [`acme-demo-${n}`, { n, repo: "acme/demo", title: `Filler Item ${n}`, type: "Feature", source: "board", class: "todo", tier: "c2/high", flow: "feature", tldr: "A filler.", worker: null, pr: null, next: "", history: {} }];
      }),
    );
    const questions = Object.fromEntries(
      Array.from({ length: 4 }, (_, index) => [
        `acme-demo-101-${10 + index}`,
        { kind: "text", item: "acme-demo-101", question: `Filler question ${index + 1}?`, recommended: null, evidence: "A filler.", options: [], draft: null, askedAt: `2026-10-30T09:5${index}:00Z` },
      ]),
    );
    expect(await devApply({ items, questions })).toBeNull();
    await $("[data-testid='hex-acme-demo-329']").waitForExist();
    await select("acme-demo-101");
    await $("[data-testid='question-acme-demo-101-13']").waitForExist();
    const measured = await browser.execute(() => {
      const boxOf = (element) => {
        const box = element.getBoundingClientRect();
        return { left: box.left, top: box.top, right: box.right, bottom: box.bottom, width: box.width };
      };
      const hive = document.querySelector("[data-testid=hive]");
      const questions = document.querySelector("[data-part=right-column]");
      const panel = document.querySelector("[data-part=tldr]");
      const card = document.querySelector("[data-part=question] > article");
      // A scroller's bar (`ScrollArea`: none, the user's look point 10) and its bottom fade's painted opacity.
      const bar = (scroller) => {
        const fade = scroller.parentElement.querySelector(":scope > [data-part=scroll-fade]");
        return { style: getComputedStyle(scroller).scrollbarWidth, barWidth: scroller.offsetWidth - scroller.clientWidth, fade: fade ? getComputedStyle(fade).opacity : null };
      };
      return {
        window: { width: document.documentElement.clientWidth, height: document.documentElement.clientHeight, inner: [window.innerWidth, window.innerHeight] },
        hive: { ...boxOf(hive), scrolls: hive.scrollHeight > hive.clientHeight, ...bar(hive) },
        questions: { ...boxOf(questions), scrolls: questions.scrollHeight > questions.clientHeight, ...bar(questions) },
        panel: boxOf(panel),
        card: boxOf(card),
      };
    });
    note("the scroll areas", measured);
    note("a card narrower than the panel above it by (px)", measured.panel.width - measured.card.width);
    // No scrollbar on WebKitGTK either: none drawn, no width taken.
    for (const scroller of [measured.hive, measured.questions]) {
      expect([scroller.style, scroller.barWidth]).toEqual(["none", 0]);
    }
    // At the top more lies below, so each shows its fade (its scroll timeline's opacity, once the content has laid out).
    note("the fades at the top", await waitForFades(true, "both fades shown at the top"));
    // Both columns scrolled half way for the look: content under the window's edges, more still below.
    await browser.execute(() => {
      for (const scroller of [document.querySelector("[data-testid=hive]"), document.querySelector("[data-part=right-column]")]) {
        scroller.scrollTop = (scroller.scrollHeight - scroller.clientHeight) / 2;
      }
    });
    await waitForScrollsAtRest();
    note("the fades half way", await waitForFades(true, "both fades shown half way"));
    await shot("scrolled-columns");
    // Scrolled to the end, nothing lies below: each fade goes.
    await browser.execute(() => {
      for (const scroller of [document.querySelector("[data-testid=hive]"), document.querySelector("[data-part=right-column]")]) {
        scroller.scrollTop = scroller.scrollHeight;
      }
    });
    note("the fades at the scroll end", await waitForFades(false, "both fades gone at the scroll end"));
    await shot("scrolled-to-end");
    expect(measured.hive.scrolls).toBe(true);
    expect(measured.questions.scrolls).toBe(true);
    expect(measured.hive.left).toBeCloseTo(0, 0);
    expect(measured.hive.bottom).toBeCloseTo(measured.window.height, 0);
    expect(measured.questions.right).toBeCloseTo(measured.window.width, 0);
    expect(measured.questions.bottom).toBeCloseTo(measured.window.height, 0);
  });
});
