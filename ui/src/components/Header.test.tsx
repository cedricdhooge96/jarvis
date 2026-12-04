import { act, screen, waitFor, within } from "@testing-library/react";
import { page, userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import { createAudioPlayer, ENGAGED_KEY } from "../audio/player";
import type { RepoEntry } from "../protocol/generated/RepoEntry";
import type { Item } from "../protocol/generated/Item";
import { historyTime } from "../model/time";
import { atWindow, FIXED_NOW, mountApp, SAMPLES, seeded, unmountAll, wakeAt } from "./test-support";

afterEach(() => {
  unmountAll();
  window.localStorage.removeItem(ENGAGED_KEY);
});

const GOLD = "rgb(242, 184, 75)";
const CYAN = "rgb(79, 216, 255)";
const MUTED = "rgb(143, 166, 186)";
const SLATE = "rgb(58, 82, 102)";
const item = SAMPLES.item;

const part = (name: string) => document.querySelector<HTMLElement>(`[data-part=${name}]`)!;


/** Waits for the first snapshot: the HUD leaves its booting state. */
async function settled(): Promise<void> {
  await waitFor(() => expect(document.querySelector("[data-hud]")?.getAttribute("data-state")).not.toBe("booting"));
}

/** Three Items whose agents are at work, and one open Question: board 6.6's paused screen. */
const WORKING_THREE = {
  "acme-demo-101": item,
  "acme-demo-102": { ...item, n: 102, worker: { state: "working", port: null, host: "This machine" } },
  "acme-demo-103": { ...item, n: 103, worker: { state: "working", port: null, host: "This machine" } },
} satisfies Record<string, Item>;

const PAUSED_AT = "2026-10-28T09:35:00Z";

describe("Settings' gear", () => {
  test("turns under a hovering mouse (its no-hover half is the phone e2e's)", async () => {
    mountApp({ fixture: seeded({}) });
    await settled();
    await userEvent.hover(screen.getByTestId("settings"));
    await waitFor(() => expect(getComputedStyle(screen.getByTestId("settings").querySelector("svg")!).rotate).toBe("45deg"));
  });
});

/*
 * Board 5.1 (user-flow P3 Task 11): the header is JARVIS, the state word, the line of connected repositories,
 * + Add work, + New batch and Pause, then sound, the bell and Settings. Stop and the report button are gone: the
 * workspace is always on (D6, D10).
 */
describe("the header's actions", () => {
  const texts = (root: HTMLElement) => [...root.querySelectorAll("button")].map((button) => button.textContent);

  test("the_header_has_add_work_new_batch_and_pause", async () => {
    mountApp({ fixture: seeded({ batch: null }) });
    await settled();

    expect(texts(part("actions"))).toEqual(["+ Add work", "+ New batch", "Pause"]);
    for (const gone of ["report", "stop", "new-run"]) {
      expect(screen.queryByTestId(gone), gone).toBeNull();
    }
    // On a wide window one row: the head, then the actions, then sound, the bell and Settings.
    await atWindow([1440, 900], () => {
      const head = document.querySelector("header")!.getBoundingClientRect();
      const actions = part("actions").getBoundingClientRect();
      const settings = screen.getByTestId("settings").getBoundingClientRect();
      expect(actions.left).toBeGreaterThanOrEqual(head.right);
      expect(settings.left).toBeGreaterThanOrEqual(actions.right);
      expect(Math.abs(actions.top + actions.height / 2 - (head.top + head.height / 2))).toBeLessThanOrEqual(1);
    });

    // + Add work opens Add work (board 4.1), and the focus comes back to it on close.
    await userEvent.click(screen.getByTestId("add-work"));
    const add = document.querySelector<HTMLDialogElement>("[data-part=add-dialog]")!;
    await waitFor(() => expect(add.open).toBe(true));
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(add.open).toBe(false));
    expect(document.activeElement).toBe(screen.getByTestId("add-work"));

    // + New batch opens New batch (board 4.3).
    await userEvent.click(screen.getByTestId("new-batch"));
    const batch = document.querySelector<HTMLDialogElement>("[data-part=new-batch-dialog]")!;
    await waitFor(() => expect(batch.open).toBe(true));
    expect(within(batch).getByRole("heading").textContent).toBe("New batch");
  });

  test("the line names the connected repositories, a Setup that waits on the user with its gold SETUP? chip", async () => {
    const connected = (state: RepoEntry["state"], connectedAt: string): RepoEntry => ({ state, proposal: null, connectedAt });
    mountApp({
      fixture: seeded({
        batch: null,
        repos: {
          "acme/site": connected("confirmed", "2026-10-28T09:02:00Z"),
          "acme/api": connected("proposed", "2026-10-28T09:01:00Z"),
          "acme/demo": connected("confirmed", "2026-10-28T09:00:00Z"),
        },
      }),
    });
    await settled();

    // In the order they were connected, as board 5.1's three.
    expect(part("repos").textContent).toBe("acme/demo · acme/api SETUP? · acme/site");
    const chip = part("repos").querySelector<HTMLElement>("[data-part=waits]")!;
    expect([getComputedStyle(chip).color, getComputedStyle(chip).borderTopColor]).toEqual([GOLD, GOLD]);
    expect(getComputedStyle(within(part("repos")).getByText("acme/api")).color).toBe(GOLD);
  });

  test("with no connected repository the line says so", async () => {
    mountApp({ fixture: seeded({ batch: null }) });
    await settled();

    expect(part("repos").textContent).toBe("No repository connected");
  });

  // D6 (P3-C C, board 6.6): the state word is PAUSED in slate, the header's button reads Resume, and the slim banner
  // says why with its own Resume. An open card does not turn the word gold: the pause is what holds the work.
  test("paused_shows_the_word_the_banner_and_two_resumes", async () => {
    mountApp({ fixture: seeded({ items: WORKING_THREE, questions: { "acme-demo-101-1": SAMPLES.choice }, paused: { at: PAUSED_AT } }) });
    await waitFor(() => expect(part("state").textContent).toBe("PAUSED"));

    expect(document.querySelector("[data-hud]")?.getAttribute("data-state")).toBe("paused");
    expect(getComputedStyle(part("state")).color).toBe(MUTED);
    expect(screen.getByTestId("pause").textContent).toBe("Resume");
    expect(screen.getByTestId("pause").dataset["action"]).toBe("resume");

    const banner = screen.getByTestId("paused");
    expect(banner.textContent).toBe("PausedNo new starts. 3 agents finish their step.Resume");
    expect(getComputedStyle(banner).borderTopColor).toBe(SLATE);
    expect(screen.getAllByRole("button", { name: "Resume" })).toHaveLength(2);
    expect(screen.queryByRole("button", { name: "Pause" })).toBeNull();
  });

  // Issue #132: while the usage limit holds starts (a window at 100 %, not reset) the word says so and until when, in
  // the held slate (board 0.1: the wait is neither the user's nor an agent's). It is no pause of the user's: the button
  // stays Pause, and there is no banner. Derived from the usage reading, so the word goes by itself at the reset.
  test("the_usage_limit_shows_paused_until_the_reset_and_no_pause_button_change", async () => {
    const resetsAt = wakeAt(2 * 3_600_000);
    const usage = { model: "Opus 5.5", modelId: "claude-opus-5-5", effort: "high", fiveHour: { usedPercentage: 100, resetsAt }, sevenDay: { usedPercentage: 38, resetsAt: wakeAt(3 * 24 * 3_600_000) }, at: wakeAt(0) };
    mountApp({ fixture: seeded({ batch: { ...SAMPLES.batch, agent: usage }, items: WORKING_THREE }) });
    await waitFor(() => expect(part("state").textContent).toBe(`PAUSED · USAGE LIMIT until ${historyTime(resetsAt, FIXED_NOW)}`));

    expect(getComputedStyle(part("state")).color).toBe(MUTED);
    expect(screen.getByTestId("pause").textContent).toBe("Pause");
    expect(screen.queryByTestId("paused")).toBeNull();
  });

  test("a_window_below_the_limit_leaves_the_state_word_alone", async () => {
    const usage = { model: "Opus 5.5", modelId: "claude-opus-5-5", effort: "high", fiveHour: { usedPercentage: 99, resetsAt: wakeAt(2 * 3_600_000) }, sevenDay: null, at: wakeAt(0) };
    mountApp({ fixture: seeded({ batch: { ...SAMPLES.batch, agent: usage }, items: WORKING_THREE }) });
    await waitFor(() => expect(part("state").textContent).toBe("WORKING"));
  });

  // Board 5.1 (`.st.cy`) and board 0.1: colour says who acts. WORKING is cyan, as Jarvis acts; with a card open the
  // word is WAITING in gold, as the user acts.
  test("WORKING reads in cyan, Jarvis's colour", async () => {
    const app = mountApp({ fixture: seeded({ items: WORKING_THREE }) });
    await waitFor(() => expect(part("state").textContent).toBe("WORKING"));
    expect(getComputedStyle(part("state")).color).toBe(CYAN);

    act(() => app.transport.apply({ questions: { "acme-demo-101-1": SAMPLES.choice } }));
    await waitFor(() => expect(part("state").textContent).toBe("WAITING"));
    expect(getComputedStyle(part("state")).color).toBe(GOLD);
  });

  test("pause_and_resume_send_their_commands", async () => {
    const app = mountApp({ fixture: seeded({ items: WORKING_THREE }) });
    await settled();
    const commands = () =>
      app.transport.sent.flatMap((request) => (request.type === "inbox.add" && request.doc.kind === "command" ? [[request.doc.type, request.doc.item]] : []));

    await userEvent.click(screen.getByTestId("pause"));
    await waitFor(() => expect(part("state").textContent).toBe("PAUSED"));
    expect(commands()).toEqual([["pause", null]]);
    expect(screen.getByTestId("paused")).toBeTruthy();

    // The banner's own Resume.
    await userEvent.click(within(screen.getByTestId("paused")).getByRole("button", { name: "Resume" }));
    await waitFor(() => expect(screen.queryByTestId("paused")).toBeNull());
    expect(commands()).toEqual([["pause", null], ["resume", null]]);
    expect(part("state").textContent).toBe("WORKING");

    // The header's Pause, then its Resume.
    await userEvent.click(screen.getByTestId("pause"));
    await waitFor(() => expect(screen.getByTestId("pause").textContent).toBe("Resume"));
    await userEvent.click(screen.getByTestId("pause"));
    await waitFor(() => expect(screen.getByTestId("pause").textContent).toBe("Pause"));
    expect(commands()).toEqual([["pause", null], ["resume", null], ["pause", null], ["resume", null]]);
  });

  test("Pause, Add work and New batch are off while the engine is down", async () => {
    const app = mountApp({ fixture: seeded({ items: WORKING_THREE }) });
    await settled();
    act(() => app.transport.emitStatus({ state: "stopped", message: "store.json is unreadable", stderrTail: [] }));

    for (const id of ["pause", "add-work", "new-batch"]) {
      await waitFor(() => expect((screen.getByTestId(id) as HTMLButtonElement).disabled, id).toBe(true));
    }
  });

  // Board 5.1's phone column and 7.6: the actions are the second row, right under the title, so Pause is in reach
  // without a scroll; each is a 44 px target, and nothing scrolls sideways.
  test("the_phone_header_keeps_pause_in_reach", async () => {
    await atWindow([390, 844], async () => {
      mountApp({ fixture: seeded({ items: WORKING_THREE }) });
      await settled();

      const head = document.querySelector("header")!.getBoundingClientRect();
      const main = part("main").getBoundingClientRect();
      const buttons = ["add-work", "new-batch", "pause"].map((id) => screen.getByTestId(id).getBoundingClientRect());
      for (const box of buttons) {
        expect(box.top).toBeGreaterThanOrEqual(head.bottom);
        expect(box.bottom).toBeLessThanOrEqual(main.top);
        expect(box.height).toBeGreaterThanOrEqual(44);
        expect(box.width).toBeGreaterThanOrEqual(44);
        expect(box.right).toBeLessThanOrEqual(390);
        expect(box.top).toBe(buttons[0]!.top);
      }
      expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(390);
    });
  });
});


/*
 * Items 8 to 10: the sound and notifications toggles are icon buttons beside Settings, each named
 * by its state; sound is on unless turned off, and a browser that still blocks audio says so.
 */
describe("the sound and notifications buttons", () => {
  const sound = () => screen.getByTestId("sound");
  const bell = () => screen.queryByTestId("notifications");
  const nameOf = (element: HTMLElement) => [element.getAttribute("aria-label"), element.getAttribute("aria-pressed")];

  test("sit in Settings' row, before it: sound, notifications, Settings", async () => {
    mountApp({ fixture: seeded() });
    await settled();
    await waitFor(() => expect(bell()).not.toBeNull());

    const row = screen.getByTestId("settings").parentElement!;
    expect([...row.querySelectorAll("button")].map((button) => button.dataset["testid"])).toEqual(["sound", "notifications", "settings"]);
  });

  test("in a browser, sound is on with nothing stored and waits for the first gesture, never showing the playing speaker", async () => {
    window.localStorage.removeItem(ENGAGED_KEY);
    mountApp({ fixture: seeded(), player: createAudioPlayer({ localStorage: window.localStorage }) });
    await settled();

    expect(nameOf(sound())).toEqual(["Sound on: press anywhere to start", "true"]);
    expect(sound().dataset["state"]).toBe("waiting");

    // Any press on the page starts it.
    await userEvent.click(part("state"));
    await waitFor(() => expect(nameOf(sound())).toEqual(["Sound on: press to mute", "true"]));
    expect(sound().dataset["state"]).toBe("on");
  });

  test("a press on the waiting sound button starts the sound, it does not mute it", async () => {
    window.localStorage.removeItem(ENGAGED_KEY);
    mountApp({ fixture: seeded(), player: createAudioPlayer({ localStorage: window.localStorage }) });
    await settled();

    await userEvent.click(sound());

    await waitFor(() => expect(sound().dataset["state"]).toBe("on"));
    expect(window.localStorage.getItem(ENGAGED_KEY)).not.toBe("false");
  });

  test("a press mutes, the choice is kept, and the next press turns it on again", async () => {
    window.localStorage.removeItem(ENGAGED_KEY);
    mountApp({ fixture: seeded(), player: createAudioPlayer({ localStorage: window.localStorage, canAutoplay: true }) });
    await settled();
    expect(nameOf(sound())).toEqual(["Sound on: press to mute", "true"]);

    await userEvent.click(sound());
    await waitFor(() => expect(nameOf(sound())).toEqual(["Sound off: press to turn on", "false"]));
    expect([sound().dataset["state"], window.localStorage.getItem(ENGAGED_KEY)]).toEqual(["off", "false"]);

    await userEvent.click(sound());
    await waitFor(() => expect(nameOf(sound())).toEqual(["Sound on: press to mute", "true"]));
    expect(window.localStorage.getItem(ENGAGED_KEY)).toBe("true");
  });

  test("the bell reads the shell's choice, and a press turns notifications off and on", async () => {
    const app = mountApp({ fixture: seeded() });
    await settled();
    await waitFor(() => expect(bell()).not.toBeNull());
    expect([...nameOf(bell()!), bell()!.dataset["state"]]).toEqual(["Notifications on: press to turn off", "true", "on"]);

    await userEvent.click(bell()!);
    await waitFor(() => expect(nameOf(bell()!)).toEqual(["Notifications off: press to turn on", "false"]));
    expect([bell()!.dataset["state"], app.shellFake.prefs.notifications]).toEqual(["off", false]);

    await userEvent.click(bell()!);
    await waitFor(() => expect(nameOf(bell()!)).toEqual(["Notifications on: press to turn off", "true"]));
    expect(app.shellFake.calls.setNotifications).toEqual([false, true]);
  });

  test("a choice the shell cannot keep leaves the bell as it was and says why in the banner", async () => {
    const app = mountApp({ fixture: seeded() });
    await settled();
    await waitFor(() => expect(bell()).not.toBeNull());
    app.shellFake.shell.setNotifications = () => Promise.reject("io");

    await userEvent.click(bell()!);

    expect((await screen.findByTestId("banner")).textContent).toBe("Notifications not changed: io");
    expect(nameOf(bell()!)).toEqual(["Notifications on: press to turn off", "true"]);

    // A later press the shell keeps takes the failure's banner away.
    app.shellFake.shell.setNotifications = () => Promise.resolve();
    await userEvent.click(bell()!);
    await waitFor(() => expect(nameOf(bell()!)).toEqual(["Notifications off: press to turn on", "false"]));
    expect(screen.queryByTestId("banner")).toBeNull();
  });

  test("a notifications choice kept off shows the struck bell from the first read", async () => {
    mountApp({ fixture: seeded(), notifications: false });
    await settled();

    await waitFor(() => expect(bell()?.dataset["state"]).toBe("off"));
    expect(nameOf(bell()!)).toEqual(["Notifications off: press to turn on", "false"]);
  });

  test("a remote tab has no shell, so no bell, and keeps the sound button", async () => {
    mountApp({ fixture: seeded(), role: "remote" });
    await settled();

    expect(bell()).toBeNull();
    expect(sound()).toBeTruthy();
  });

  test("at 390 px the three buttons fit beside the title, 44 px each, with no sideways scroll", async () => {
    const size = [window.innerWidth, window.innerHeight] as const;
    try {
      await page.viewport(390, 844);
      mountApp({ fixture: seeded() });
      await settled();
      await waitFor(() => expect(bell()).not.toBeNull());

      const header = document.querySelector("header")!;
      for (const button of [sound(), bell()!, screen.getByTestId("settings")]) {
        const box = button.getBoundingClientRect();
        expect([box.width, box.height]).toEqual([44, 44]);
        expect(box.right).toBeLessThanOrEqual(390);
        expect(box.top).toBe(header.getBoundingClientRect().top);
      }
      expect(header.scrollWidth).toBeLessThanOrEqual(header.clientWidth);
      expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(390);
    } finally {
      await page.viewport(...size);
    }
  });
});
