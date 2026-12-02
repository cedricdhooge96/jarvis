import type { Locator, Page } from "@playwright/test";
import type { GatewayView } from "../src/protocol/generated/GatewayView";
import type { HostState } from "../src/protocol/generated/HostState";
import type { InboxEntry } from "../src/protocol/generated/InboxEntry";
import { devHook, expect, readFixture, seedHiveOpen, type FixtureName } from "./support";

/*
 * The browser sweeps' checks (`phone.spec.ts`, `settings.spec.ts`, spec §5.5): a state on the screen
 * is checked for no sideways scroll (the page's, an open dialog's, and nothing drawn past the right
 * edge), for nothing a finger cannot reach (a fact only in a tooltip, a text cut short with no touch
 * path), and below the wide breakpoint for touch targets of at least 44 × 44 CSS px; then saved as a
 * PNG, which a Fable agent judges. No control is exempt. Every control is measured wherever it is
 * scrolled to, inside a dialog that scrolls too; with a modal open, only the modal's.
 */

/** The smallest touch target, in CSS px (spec §5.5). */
const MIN_TARGET = 44;

/** The house's wide breakpoint (`WIDE_QUERY`, 75rem): below it a window is a phone's or a narrow one. */
const WIDE_PX = 1200;

/** What a finger can press. */
const INTERACTIVE =
  "button, a[href], input, select, textarea, [role=button], [role=switch], [role=tab], [role=checkbox], [role=radio]";

/**
 * Every visible control smaller than 44 × 44 CSS px, named for the failure message. With a modal
 * dialog open only the dialog counts: the page behind it is inert.
 */
async function smallTargets(page: Page): Promise<string[]> {
  return page.evaluate(
    ([selector, min]) => {
      const modals = [...document.querySelectorAll<HTMLDialogElement>("dialog:modal")];
      const scope: ParentNode = modals.at(-1) ?? document;
      return [...scope.querySelectorAll<HTMLElement>(selector)].flatMap((element) => {
        if (!element.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true })) {
          return [];
        }
        const { width, height } = element.getBoundingClientRect();
        if (width === 0 || height === 0 || (width >= min && height >= min)) {
          return [];
        }
        const name =
          element.getAttribute("aria-label") ??
          element.getAttribute("data-action") ??
          element.getAttribute("data-part") ??
          (element.textContent ?? "").trim().slice(0, 30);
        return [`${element.tagName.toLowerCase()} "${name}" ${Math.round(width)}×${Math.round(height)}`];
      });
    },
    [INTERACTIVE, MIN_TARGET] as const,
  );
}

/**
 * Sideways scroll, in px, of the page, each open dialog and every box that scrolls (a box with
 * `overflow-y: auto` scrolls sideways too); and whatever visible is drawn past the window's right
 * edge outside such a box (an `overflow: hidden` box would hide it from every `scrollWidth`). One
 * box may scroll sideways: a row of `Tabs` that scrolls sideways by design (`data-scrolls="sideways"`:
 * the flow tabs on a phone, Ruling R43 of P4); a text field scrolls its own value.
 */
async function sideways(page: Page): Promise<{ scroll: Record<string, number>; pastTheEdge: string[] }> {
  return page.evaluate(() => {
    const root = document.documentElement;
    const scroll: Record<string, number> = { page: root.scrollWidth - root.clientWidth };
    const visible = (element: Element) => element.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true });
    const scrolls = (element: Element) => ["auto", "scroll"].includes(getComputedStyle(element).overflowX);
    const isField = (element: Element) => ["input", "textarea", "select"].includes(element.localName);
    // A row of tabs that scrolls sideways by design (the flow tabs on a phone, Ruling R43 of P4): a swipe reaches each.
    const isTabRow = (element: Element) => element.getAttribute("role") === "tablist" && element.getAttribute("data-scrolls") === "sideways";
    for (const box of document.body.querySelectorAll("*")) {
      if (visible(box) && scrolls(box) && !isField(box) && !isTabRow(box)) {
        const name = box.getAttribute("aria-label") ?? box.getAttribute("data-part") ?? box.getAttribute("data-testid") ?? box.localName;
        scroll[`${box.localName} "${name}"`] = box.scrollWidth - box.clientWidth;
      }
    }
    const insideAScroller = (element: Element): boolean => {
      for (let box = element.parentElement; box && box !== document.body; box = box.parentElement) {
        if (scrolls(box)) {
          return true;
        }
      }
      return false;
    };
    const pastTheEdge = [...document.body.querySelectorAll("*")]
      .filter(visible)
      .filter((element) => {
        const { right, width } = element.getBoundingClientRect();
        return width > 0 && right > root.clientWidth + 0.5 && !insideAScroller(element);
      })
      .map((element) => `${element.tagName.toLowerCase()} "${(element.textContent ?? "").trim().slice(0, 30)}"`);
    return { scroll, pastTheEdge };
  });
}

/**
 * What the screen hides from a finger, with no touch path to it: a visible element whose `title`
 * (a tooltip, which a phone cannot hover) says more than it shows, and a text cut short (an
 * ellipsis or a line clamp). A cut text has its touch path when a control names it in
 * `aria-controls` (the brief's More) or it is the head line of a shut fold whose toggle opens what
 * it sums up (the history's Show history). Each is named by its nearest hook.
 */
async function hiddenFromTouch(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const visible = (element: Element) => element.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true });
    const isCut = (element: Element) => {
      const style = getComputedStyle(element);
      return (
        (style.textOverflow === "ellipsis" && element.scrollWidth > element.clientWidth + 1) ||
        (style.webkitLineClamp !== "none" && element.scrollHeight > element.clientHeight + 1)
      );
    };
    // A closed Question's row cuts its answer to one line on a desktop, whole in its title (`ListRow`): the row's
    // press opens the read-only card that holds the whole answer.
    // Only the titled answer, the toggle's last part: never its heading nor its relay ("Not taken HH:MM: <note>").
    const isRowAnswer = (element: Element) =>
      element.parentElement?.matches("[data-action=expand][data-question]") === true &&
      element.hasAttribute("title") &&
      element === element.parentElement.lastElementChild &&
      element !== element.parentElement.firstElementChild;
    const hasTouchPath = (element: Element) =>
      isRowAnswer(element) ||
      (element.id !== "" && document.querySelector(`[aria-controls="${CSS.escape(element.id)}"]`) !== null) ||
      element.closest("[data-collapsed]")?.querySelector("[data-action=toggle-history]") != null ||
      // A step card's cut name (board 3.6's phone): the card opens the step's panel, whose heading is the whole name.
      (element.matches("[data-part=step-name]") && element.closest("[data-action=open-step]") != null) ||
      // A Needs you row's cut title (board 7.6's phone): the row opens its card, whose head and title say it whole.
      (element.matches("[data-part=ask-title]") && element.closest("[data-action=open-ask]") != null) ||
      // An epic cell's cut title (issue #63, the flower): the cell opens the epic's panel, whose title is the whole name.
      (element.matches("[data-part=title]") && element.closest(".cell-epic [data-action=select]") != null) ||
      // A picked picture's cut name: its thumbnail opens the viewer, whose title is the whole name.
      (element.matches("[data-part=file-stem]") && element.closest("li")?.querySelector("button[aria-haspopup=dialog]") != null);
    const nameOf = (element: Element) => {
      const marked = element.closest("[data-part], [data-action], [data-testid]");
      const mark = marked?.getAttribute("data-part") ?? marked?.getAttribute("data-action") ?? marked?.getAttribute("data-testid") ?? element.localName;
      return `${mark}: ${(element.textContent ?? "").trim().slice(0, 30)}`;
    };
    const titled = [...document.body.querySelectorAll("[title]")].filter(
      (element) => visible(element) && !isRowAnswer(element) && (isCut(element) || (element.textContent ?? "").trim() !== element.getAttribute("title")),
    );
    const cut = [...document.body.querySelectorAll("*")].filter(
      (element) => visible(element) && !["input", "textarea", "select"].includes(element.localName) && isCut(element) && !hasTouchPath(element),
    );
    return [...titled.map((element) => `title ${nameOf(element)}`), ...cut.map((element) => `cut ${nameOf(element)}`)];
  });
}

/**
 * Waits until every animation that ends has ended (a card's entry, a cell's flip, a fold's opening),
 * no fixed sleep; the endless ones (the reactor's spin, a working ring's sweep) are left running, and
 * so are those on a scroll timeline (a `ScrollArea`'s fade), which follow a scroll and end by none.
 */
export async function settled(page: Page): Promise<void> {
  await page.evaluate(() =>
    Promise.all(
      document
        .getAnimations()
        .filter((animation) => animation.timeline === document.timeline && animation.effect?.getComputedTiming().endTime !== Number.POSITIVE_INFINITY)
        .map((animation) => animation.finished.catch(() => undefined)),
    ),
  );
}

/** How a state is saved: the whole page, a part of it (a card), or with `view` the window as it is (a dialog, which scrolls inside itself). */
export type Shot = { part?: Locator; view?: true };

/**
 * Checks the state on the screen and saves it as `path`: no sideways scroll, nothing hidden from a
 * finger, and below the wide breakpoint no touch target under 44 × 44 px. Each check is soft, so one
 * run reports every state.
 */
export async function checkAndSave(page: Page, state: string, path: string, shot: Shot = {}): Promise<void> {
  await settled(page);
  const { scroll, pastTheEdge } = await sideways(page);
  for (const [where, px] of Object.entries(scroll)) {
    expect.soft(px, `${state}: no sideways scroll in the ${where}`).toBeLessThanOrEqual(0);
  }
  expect.soft(pastTheEdge, `${state}: nothing is drawn past the right edge`).toEqual([]);
  if ((page.viewportSize()?.width ?? 0) < WIDE_PX) {
    expect.soft(await smallTargets(page), `${state}: every touch target is at least 44 × 44 px`).toEqual([]);
  }
  expect.soft(await hiddenFromTouch(page), `${state}: nothing is in a tooltip or cut short without a touch path`).toEqual([]);
  if (shot.part) {
    await shot.part.screenshot({ path });
  } else {
    await page.screenshot({ path, fullPage: !shot.view });
  }
}

/**
 * Scrolls an open dialog's scroller one screenful on (a page dialog's `:scope > main`, its one
 * scroller, never its rail; else the dialog's first box that scrolls), or with `first` back to its
 * top; false once nothing is left to show.
 */
export function scrollOn(dialog: Locator, first: boolean): Promise<boolean> {
  return dialog.evaluate((element, isFirst) => {
    const scrolls = (box: Element) => ["auto", "scroll"].includes(getComputedStyle(box).overflowY) && box.scrollHeight > box.clientHeight;
    const main = element.querySelector(":scope > main");
    const box = main ? (scrolls(main) ? main : null) : [element, ...element.querySelectorAll("*")].find(scrolls);
    if (!box) {
      return isFirst;
    }
    if (isFirst) {
      box.scrollTop = 0;
      return true;
    }
    const before = box.scrollTop;
    // A screenful less what a pinned foot covers, and a line to keep.
    box.scrollTop = before + box.clientHeight - 120;
    return box.scrollTop > before;
  }, first);
}

/** Opens `fixture` (a remote tab by default: no shell), the clock pinned to the fixture's `now`, a phone's hive open (`seedHiveOpen`). */
export async function open(page: Page, fixture: FixtureName, query = "&role=remote"): Promise<void> {
  await page.clock.setFixedTime(readFixture(fixture).now);
  await seedHiveOpen(page);
  await page.goto(`/?fixture=${fixture}${query}`);
  await page.waitForFunction(() => window.__jarvisDev !== undefined);
}

/** Opens `fixture`'s HUD in `role`, once it shows. */
export async function openHud(page: Page, fixture: FixtureName, role: "remote" | "desktop" = "remote"): Promise<void> {
  await open(page, fixture, role === "remote" ? "&role=remote" : "");
  await expect(page.locator("[data-hud]")).toBeVisible();
}

/** Sets a host's connection state, as its supervisor reports it (`__jarvisDev.setHostState`). */
export async function hostState(page: Page, name: string, state: HostState): Promise<void> {
  await page.evaluate(([host, next]) => window.__jarvisDev?.setHostState(host, next), [name, state] as const);
}

/**
 * Scrolls a page dialog's main so `section` is at its top, for the window's picture of it: the main
 * alone, as a finger would, never the sheet around it (whose head and foot stay put).
 */
export async function toTop(section: Locator): Promise<void> {
  await section.evaluate((element) => {
    const main = element.closest("main");
    if (main === null) {
      element.scrollIntoView({ block: "start" });
      return;
    }
    main.scrollTop += element.getBoundingClientRect().top - main.getBoundingClientRect().top;
  });
}

/**
 * A reviewer `choice` asked again (the engine's `asked_again`): the user's free answer, one long word with no break in it, taken
 * with "not a GitHub login" at the instant the same Question was asked again under the next id. Its card quotes the
 * refused answer (`refusalText`) under its title. On the `working` fixture (`now` 10:00).
 */
export async function askedAgain(page: Page): Promise<Locator> {
  const refusedAt = "2026-10-30T09:51:01.000Z";
  const reviewer = {
    kind: "choice",
    item: null,
    repo: "acme/demo",
    question: "Who reviews acme/demo?",
    recommended: null,
    evidence: "No CODEOWNERS entry names a reviewer; answer with a GitHub login.",
    options: [],
    draft: null,
    askedAt: "2026-10-30T09:50:00.000Z",
  };
  await page.evaluate((entries) => window.__jarvisDev?.take(entries), [
    {
      id: "1793353860000-answer-refused",
      kind: "answer",
      question: "repo-acme-demo-1",
      questionAskedAt: reviewer.askedAt,
      answer: `thefrontendteam${"andwhoeverisoncall".repeat(8)}thisweek`,
      attachments: [],
      at: "2026-10-30T09:51:00.000Z",
      doneAt: refusedAt,
      note: "not a GitHub login",
    },
  ] as InboxEntry[]);
  await devHook(page, "apply", { questions: { "repo-acme-demo-1": reviewer, "repo-acme-demo-2": { ...reviewer, askedAt: refusedAt } } });
  const card = page.getByTestId("question-repo-acme-demo-2");
  await expect(card).toContainText("was not taken: not a GitHub login");
  return card;
}

/**
 * An answered QA plan (the user's look at 3c: it keeps the QA look): on the `working` fixture, demo-105's plan
 * with its first test failed with a note and every other passed, sent. Returns its closed row, shut.
 */
export async function answeredQa(page: Page): Promise<Locator> {
  await page.getByTestId("hex-acme-demo-105").click();
  const qa = page.getByTestId("question-acme-demo-105-1");
  await qa.locator("[data-action=qa-mark][data-verdict=fail]").first().click();
  await qa.locator("[data-qa-note]").first().fill("The button sits under the table on a phone, not above it.");
  await qa.locator("[data-action=qa-next]").click();
  // Each Pass folds its test and opens the next, until none is left open.
  const pass = qa.locator("[data-action=qa-mark][data-verdict=pass]");
  while ((await pass.count()) > 0) {
    await pass.first().click();
  }
  await qa.locator("[data-action=qa-send]").click();
  const row = page.getByTestId("row-acme-demo-105-1");
  await expect(row).toBeVisible();
  return row;
}

/**
 * A QA plan relayed to its Worker, then its round 2 (the engine's `qa_relay`, then the next `QA:` line): on the
 * `working` fixture, demo-105's round-1 plan answered and taken at 09:52 with its relay note, and the round-2 plan
 * asked at 09:58 under the next id. Returns the round-1 row, shut, under the open round-2 card.
 */
export async function relayedQaRound2(page: Page): Promise<Locator> {
  const round1 = readFixture("working").hud.questions["acme-demo-105-1"];
  await page.evaluate((entries) => window.__jarvisDev?.take(entries), [
    {
      id: "1793353920000-answer-qa",
      kind: "answer",
      question: "acme-demo-105-1",
      questionAskedAt: round1?.askedAt,
      answer: "QA1 FAIL: The button sits under the table on a phone, not above it.\nQA2 PASS\nQA3 PASS\nQA4 PASS\nQA5 PASS",
      attachments: [],
      at: "2026-10-30T09:51:00.000Z",
      doneAt: "2026-10-30T09:52:00.000Z",
      note: "Sent to gh-105 with the QA results.",
    },
  ] as InboxEntry[]);
  await devHook(page, "apply", { questions: { "acme-demo-105-2": { ...round1, round: 2, askedAt: "2026-10-30T09:58:00.000Z" } } });
  await page.getByTestId("hex-acme-demo-105").click();
  await expect(page.getByTestId("question-acme-demo-105-2")).toBeVisible();
  const row = page.getByTestId("row-acme-demo-105-1");
  await expect(row).toBeVisible();
  return row;
}

/**
 * Every kind's closed row (the user, after 3c: each keeps its card's tone): on the `working` fixture, demo-101's
 * choice answered and not taken ("answer one of the options", asked again under the next id), its confirm and
 * text answered and relayed and its permission prompt allowed. Returns each closed row by
 * its kind, with demo-101 selected.
 */
export async function closedRows(page: Page): Promise<Record<"choice" | "confirm" | "text" | "permission", Locator>> {
  const { questions } = readFixture("working").hud;
  const asked = (id: string) => questions[id]?.askedAt ?? "";
  const refusedAt = "2026-10-30T09:41:00.000Z";
  await page.evaluate((entries) => window.__jarvisDev?.take(entries), [
    { id: "1793353700000-answer-choice", kind: "answer", question: "acme-demo-101-1", questionAskedAt: asked("acme-demo-101-1"), answer: "Next to the search box", attachments: [], at: "2026-10-30T09:40:00.000Z", doneAt: refusedAt, note: "answer one of the options" },
    { id: "1793353760000-answer-confirm", kind: "answer", question: "acme-demo-101-2", questionAskedAt: asked("acme-demo-101-2"), answer: "Yes", attachments: [], at: "2026-10-30T09:42:00.000Z", doneAt: "2026-10-30T09:42:30.000Z", note: null },
    { id: "1793353820000-answer-text", kind: "answer", question: "acme-demo-101-3", questionAskedAt: asked("acme-demo-101-3"), answer: "runs-export.csv", attachments: [], at: "2026-10-30T09:43:00.000Z", doneAt: "2026-10-30T09:43:30.000Z", note: null },
    { id: "1793353940000-approval-permission", kind: "approval", question: "acme-demo-101-5", questionAskedAt: asked("acme-demo-101-5"), decision: "allow", at: "2026-10-30T09:45:00.000Z", doneAt: null, note: null },
  ] as InboxEntry[]);
  await devHook(page, "apply", { questions: { "acme-demo-101-6": { ...questions["acme-demo-101-1"], askedAt: refusedAt } } });
  await page.getByTestId("hex-acme-demo-101").click();
  const rows = {
    choice: page.getByTestId("row-acme-demo-101-1"),
    confirm: page.getByTestId("row-acme-demo-101-2"),
    text: page.getByTestId("row-acme-demo-101-3"),
    permission: page.getByTestId("row-acme-demo-101-5"),
  };
  for (const row of Object.values(rows)) {
    await expect(row).toBeVisible();
  }
  return rows;
}

/**
 * The gateway on and listening on Mac or Linux (the Tailscale-only channel), Tailscale running with no serve of
 * Jarvis's yet, pair by itself off its default (Changed lists it), two devices paired: the phone by itself and connected
 * now, a laptop confirmed by the user and seen earlier. Invented values with the reserved suffix, never a real tailnet name.
 */
export const PAIRED: GatewayView = {
  enabled: true,
  port: 18765,
  listening: true,
  error: null,
  pairByItself: false, devicesChangeWhatRuns: false, changes: [],
  channel: "socket",
  tailscale: { state: { kind: "running" }, dnsName: "desk.tail-example.invalid", login: "user@example.invalid", tagged: false, serve: { kind: "off" } },
  asks: [],
  devices: [
    { id: "a1b2c3d4e5f60718", name: "Phone", pairedBy: "itself", pairedAt: "2026-10-28T09:00:00Z", lastSeenAt: "2026-10-28T09:40:00Z", connected: true },
    { id: "0817f6e5d4c3b2a1", name: "A laptop with a rather long device name", pairedBy: "code", pairedAt: "2026-10-27T18:00:00Z", lastSeenAt: "2026-10-28T08:00:00Z", connected: false },
  ],
};

/** The desktop's address on the tailnet, as Tailscale serves the HUD there (invented). */
export const SERVED_ADDRESS = "https://desk.tail-example.invalid";

/** `PAIRED` served by Tailscale at `SERVED_ADDRESS` (board 7.4): the section shows the address and the QR code. */
export const SERVED: GatewayView = { ...PAIRED, tailscale: { ...PAIRED.tailscale, serve: { kind: "on", url: SERVED_ADDRESS } } };

/**
 * What the fake engine answers each `remote.check` from now on: `ok` with no result, as the engine answers once it has
 * read Tailscale (`engine/tests/tailnet.rs`, `the_view_shows_stopped_and_needs_login`). The Remote HUD section sends it
 * when it opens, so a spec that opens the section gives it (the fake restates no engine rule, Task 1).
 */
export async function setRemoteCheckReply(page: Page): Promise<void> {
  await devHook(page, "setReply", { kind: "remote.check", outcome: { ok: true } });
}

/**
 * What the fake engine answers each `gateway.pair` from now on (it restates no engine rule, Task 1): a code good for 10
 * minutes from `now` (the page's pinned clock), at the desktop's pair address, as the engine's Task 10 answers. It also
 * gives the section's `remote.check` its reply (`setRemoteCheckReply`), as every spec that sets a pair reply opens it.
 */
export async function setPairReply(page: Page, now: string, code = "ABCD2345"): Promise<void> {
  await setRemoteCheckReply(page);
  await devHook(page, "setReply", {
    kind: "gateway.pair",
    outcome: { ok: true, result: { code, expiresAt: new Date(Date.parse(now) + 10 * 60_000).toISOString(), url: `${SERVED_ADDRESS}/#pair=${code}` } },
  });
}
