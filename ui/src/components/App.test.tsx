import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { StrictMode } from "react";
import { afterEach, describe, expect, test } from "vitest";
import { startHud } from "../boot";
import { clockTime } from "../model/time";
import type { AudioPlayer } from "../audio/player";
import type { Clock } from "../store/clock";
import type { MotionStore } from "../store/motion";
import type { PageEnvironment } from "../store/pump";
import type { HudStore } from "../store/store";
import { App } from "./App";
import { FIXTURE_NAMES, loadFixture } from "../transport/fixture";
import {
  fakeShell,
  manualClock,
  mountApp,
  nextFrames,
  OTHER_ITEM,
  recordingPlayer,
  RecordingTransport,
  SAMPLES,
  seeded,
  seedWith,
  unmountAll,
} from "./test-support";

afterEach(unmountAll);

const choice = {
  kind: "choice",
  item: null,
  question: "Which approach?",
  recommended: "A",
  evidence: "",
  options: ["A", "B"],
  draft: null,
  askedAt: "2026-10-30T10:00:00.000Z",
};

test("App shows the HUD while the engine starts", async () => {
  mountApp({ status: { state: "starting", message: null, stderrTail: [] } });
  expect(await screen.findByTestId("hive")).toBeTruthy();
  expect(screen.getByTestId("engine-status").dataset["state"]).toBe("starting");
});

test("audio plays one announcement under StrictMode", async () => {
  const app = mountApp();
  await screen.findByTestId("hive");
  await nextFrames();
  app.transport.apply({ questions: { "run-7": choice } });
  await waitFor(() => expect(app.playerFake.batches).toHaveLength(1));
  await nextFrames();
  await nextFrames();
  expect(app.playerFake.batches).toHaveLength(1);
  expect(app.playerFake.batches[0]).toContainEqual({ kind: "card-entered", questionId: "run-7" });
});

test("renders a cell per item and the open question", async () => {
  mountApp({ fixture: seedWith() });
  const hive = await screen.findByTestId("hive");

  expect(within(hive).getByTestId("hex-acme-demo-101")).toBeTruthy();
  const column = document.querySelector<HTMLElement>("[data-part=question]")!;
  expect(within(column).getByTestId("question-acme-demo-101-1").textContent).toContain("Where does the Export button go?");
  const hud = document.querySelector<HTMLElement>("[data-hud]")!;
  expect([hud.dataset["state"], hud.dataset["question"]]).toEqual(["working", "open"]);
  expect(screen.queryByTestId("banner")).toBeNull();
});

/** A counter of what is still subscribed: each `subscribe` wrapped, so its unsubscribe counts down. */
function liveCount() {
  const count = { live: 0 };
  function track(subscribe: (listener: () => void) => () => void) {
    return (listener: () => void) => {
      count.live += 1;
      const off = subscribe(listener);
      let isOff = false;
      return () => {
        if (!isOff) {
          isOff = true;
          count.live -= 1;
        }
        off();
      };
    };
  }
  return { count, track };
}

test("stops the subscriptions on unmount", async () => {
  // The runtime as main.tsx builds it, with the batches the pump hands the player recorded and
  // the subscribers of the store, the clock, the motion slice and the player counted.
  const fixture = seedWith();
  const transport = new RecordingTransport(fixture);
  const page: PageEnvironment = { isHidden: () => false };
  const pumped = recordingPlayer();
  const stores = liveCount();
  const clocks = liveCount();
  const motions = liveCount();
  const players = liveCount();
  const ticking = manualClock(fixture.now);
  const clock: Clock = { now: ticking.now, subscribe: clocks.track(ticking.subscribe) };
  const runtime = startHud({ transport, clock, shell: fakeShell().shell, player: pumped.player, page });
  const store: HudStore = { ...runtime.store, subscribe: stores.track(runtime.store.subscribe) };
  const motion: MotionStore = { ...runtime.motion, subscribe: motions.track(runtime.motion.subscribe) };
  const player: AudioPlayer = { ...runtime.player, subscribe: players.track(runtime.player.subscribe) };
  const live = () => ({ store: stores.count.live, clock: clocks.count.live, motion: motions.count.live, player: players.count.live });
  const view = render(
    <StrictMode>
      <App store={store} clock={clock} motion={motion} player={player} shell={runtime.shell} alert={runtime.alert} assets={runtime.assets} onForget={runtime.onForget} />
    </StrictMode>,
  );
  await screen.findByTestId("hex-acme-demo-101");
  // Mounted, the counters see the App's subscriptions, and a snapshot's batch reaches the player. Nothing on this
  // screen reads the clock each tick since the countdown went (user-flow P3 Task 11), so only the others must count.
  const mounted = live();
  expect([mounted.store, mounted.motion, mounted.player].every((count) => count > 0)).toBe(true);
  const asked = {
    kind: "confirm",
    item: "acme-demo-101",
    question: "Go on?",
    recommended: "Yes",
    evidence: "",
    options: ["Yes", "No"],
    draft: null,
    askedAt: "2026-10-30T10:00:00.000Z",
  };
  act(() => transport.apply({ items: { "acme-demo-102": OTHER_ITEM }, questions: { "acme-demo-101-8": asked } }));
  await nextFrames();
  expect(pumped.batches.flat()).toContainEqual({ kind: "card-entered", questionId: "acme-demo-101-8" });

  view.unmount();
  runtime.stop();
  pumped.batches.length = 0;
  const stopped = runtime.store.getSnapshot();
  act(() => transport.apply({ items: { "acme-demo-103": { ...OTHER_ITEM, n: 103 } }, questions: { "acme-demo-101-9": asked } }));
  ticking.advance(1_000);
  await nextFrames();

  expect({ ...live(), batches: pumped.batches }).toEqual({ store: 0, clock: 0, motion: 0, player: 0, batches: [] });
  // The store no longer hears the transport: the snapshot after stop moves no view.
  expect(runtime.store.getSnapshot()).toBe(stopped);
  expect(document.querySelector("[data-hud]")).toBeNull();
});

const STOPPED_ENGINE = { state: "stopped", message: "store.json is unreadable", stderrTail: ["link lost"] } as const;

describe("offline", () => {
  test("one banner shows at a time: a notice waits behind the engine status and comes back once it is ready", async () => {
    // Failure, then notice; the app's engine status takes the failure's place.
    const app = mountApp({ fixture: seedWith(), failNext: "io" });
    await screen.findByTestId("question-acme-demo-101-1");
    const first = screen.getByTestId("question-acme-demo-101-1").querySelector<HTMLButtonElement>('[data-action="answer"][data-option="0"]')!;
    await act(async () => fireEvent.click(first));
    const notice = await screen.findByTestId("banner");
    expect(notice.textContent).toBe("Answer not sent: injected failure");
    expect(notice.parentElement?.hasAttribute("data-hud")).toBe(true);

    act(() => app.transport.emitStatus({ ...STOPPED_ENGINE, stderrTail: [] }));
    expect(screen.getByTestId("engine-status").parentElement?.hasAttribute("data-hud")).toBe(true);
    expect(screen.queryByTestId("banner")).toBeNull();

    act(() => app.transport.emitStatus({ state: "ready", message: null, stderrTail: [] }));
    expect(screen.queryByTestId("engine-status")).toBeNull();
    expect(screen.getByTestId("banner").textContent).toBe("Answer not sent: injected failure");
  });

  test("paints offline when a subscription fails", async () => {
    // The app's "subscription fails" is the engine stopping (§3 Changed).
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-101": SAMPLES.item } }) });
    await screen.findByTestId("core");
    act(() => app.transport.emitStatus({ ...STOPPED_ENGINE, stderrTail: [...STOPPED_ENGINE.stderrTail] }));

    const offline = await screen.findByTestId("offline");
    expect(offline.textContent).toContain("OFFLINE");
    expect(document.querySelector("[data-hud]")?.getAttribute("data-state")).toBe("offline");
    expect(screen.queryByTestId("core")).toBeNull();
    expect(screen.getByTestId("engine-status").dataset["state"]).toBe("stopped");
  });

  test("shows the time of the last snapshot after a subscription fails", async () => {
    // The last snapshot arrives at the fixture's now (10:00); the engine stops five minutes later.
    const app = mountApp({ fixture: seeded() });
    await screen.findByTestId("core");
    const arrived = new Date(app.clock.now()).toISOString();
    act(() => app.clock.advance(5 * 60_000));
    act(() => app.transport.emitStatus({ ...STOPPED_ENGINE, stderrTail: [] }));

    const offline = await screen.findByTestId("offline");
    expect(offline.textContent).toContain(`last data ${clockTime(arrived)}`);
    expect(clockTime(arrived)).not.toBe(clockTime(new Date(app.clock.now()).toISOString()));
  });

  test("an out-of-date remote page says so on its root, for a script", async () => {
    const app = mountApp({ fixture: seeded() });
    await screen.findByTestId("core");
    expect(document.querySelector("[data-hud]")?.hasAttribute("data-hud-state")).toBe(false);
    act(() => app.transport.emitStatus({ state: "out-of-date", message: "This page is older than Jarvis on the desktop: reload it.", stderrTail: [] }));
    await screen.findByTestId("engine-status");
    expect(document.querySelector("[data-hud]")?.getAttribute("data-hud-state")).toBe("out-of-date");
  });

  // The workspace is always on: a closed batch is no reason to read online while the engine is down.
  test("a workspace whose batch is closed reads offline while the engine is down", async () => {
    mountApp({ fixture: "stopped", status: { ...STOPPED_ENGINE, stderrTail: [] } });
    expect(await screen.findByTestId("offline")).toBeTruthy();
    expect(document.querySelector("[data-hud]")?.getAttribute("data-state")).toBe("offline");
  });
});

describe("a batch's facts in the banner slot", () => {
  const BOARD_ERROR = "The board could not be read: no such view. Jarvis reads it again at each poll.";

  test("the board error shows until it clears", async () => {
    const app = mountApp({ fixture: seeded({ batch: { ...SAMPLES.batch, state: "working", boardError: "no such view" } }) });

    expect((await screen.findByTestId("board-error")).textContent).toBe(BOARD_ERROR);

    act(() => app.transport.apply({ workspace: { batches: { run: { boardError: null } } } }));

    await waitFor(() => expect(screen.queryByTestId("board-error")).toBeNull());
  });
});

// User-flow P3 Task 11: the workspace is always on, so there is no start screen: with no batch and no Item the HUD
// shows its main screen, the header's + Add work, + New batch and Pause, the hive and the reactor.
test("no_start_view_exists", async () => {
  mountApp({ fixture: seeded({ batch: null }) });
  await screen.findByTestId("core");

  const root = document.querySelector<HTMLElement>("[data-hud]")!;
  expect(root.dataset["view"]).toBe("main");
  expect(root.dataset["state"]).toBe("waiting");
  expect(document.querySelector("[data-part=start]")).toBeNull();
  for (const id of ["hive", "reactor", "add-work", "new-batch", "pause"]) {
    expect(screen.getByTestId(id), id).toBeTruthy();
  }
  expect(FIXTURE_NAMES).not.toContain("start");
});

// The Review desk (boards R.3, R.4): the Reviews chip draws the desk in the hive's and the reactor's columns.
describe("the desk", () => {
  async function onDesk() {
    const app = mountApp({ fixture: "reviews" });
    await screen.findByTestId("hive");
    fireEvent.click(within(document.querySelector<HTMLElement>("[data-part=batch-chips]")!).getByRole("radio", { name: /^Reviews/ }));
    return { app, desk: await screen.findByRole("region", { name: "Review desk" }) };
  }

  test("the Reviews chip draws the desk, not the hive and the reactor", async () => {
    const { desk } = await onDesk();
    expect(screen.queryByTestId("hive")).toBeNull();
    expect(screen.queryByRole("region", { name: "Reactor" })).toBeNull();
    expect(within(desk).getByText("One at a time · 3")).toBeTruthy();
    expect(desk.querySelectorAll("[data-part=desk-row]").length).toBeGreaterThan(0);
  });

  test("a row press brings its card up in Needs you", async () => {
    const { desk } = await onDesk();
    fireEvent.click(within(desk).getByRole("button", { name: "Show the card of api #497" }));
    const column = document.querySelector<HTMLElement>("[data-part=question]")!;
    await waitFor(() => expect(within(column).getByTestId("question-review-acme-api-497-4f1c2a9b7e3d")).toBeTruthy());
    expect(desk.querySelector("[data-item=acme-api-497]")!.hasAttribute("data-focused")).toBe(true);
  });

  test("skip on a row writes the skip command", async () => {
    const { app, desk } = await onDesk();
    fireEvent.click(within(desk.querySelector<HTMLElement>("[data-item=acme-api-497]")!).getByRole("button", { name: "Skip" }));
    await waitFor(() => expect(app.transport.inbox().some((entry) => entry.kind === "command" && entry.type === "skip" && entry.item === "acme-api-497")).toBe(true));
  });

  // Board R.7: APPROVE n writes `approveLane`; the engine asks its confirm card, which shows under the Reviews chip.
  test("approve n sends approveLane and its confirm card comes up", async () => {
    const { app, desk } = await onDesk();
    act(() => app.transport.setReviewViews({ "acme-api-482": { lane: { inLane: true, approvesByItself: false, sending: false } } }));
    fireEvent.click(await within(desk).findByRole("button", { name: "Approve 1" }));
    await waitFor(() => expect(app.transport.inbox().some((entry) => entry.kind === "batchSettings" && entry.batch === "b7" && entry.approveLane === true)).toBe(true));
    const column = document.querySelector<HTMLElement>("[data-part=question]")!;
    const card = await within(column).findByTestId("question-b7-approve-1");
    expect(within(card).getByText("acme/api #482 Bump spring-boot from 3.4 to 3.5")).toBeTruthy();
    // This page's press asked it: the focus opens on Back.
    await waitFor(() => expect(document.activeElement).toBe(within(card).getByRole("button", { name: "Back · Esc" })));
    // A second press while the card is open brings it up and sends nothing. The fake engine keeps only the newest taken
    // `batchSettings` doc of a batch, as the engine's slice does, so the doc's id says whether a second one went.
    const approveDocs = () => app.transport.inbox().filter((entry) => entry.kind === "batchSettings" && entry.approveLane === true).map((entry) => entry.id);
    const first = approveDocs();
    fireEvent.click(within(desk).getByRole("button", { name: "Approve 1" }));
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(approveDocs()).toEqual(first);
    fireEvent.keyDown(within(card).getByRole("button", { name: "Back · Esc" }), { key: "Escape" });
    await waitFor(() => expect(app.transport.inbox().some((entry) => entry.kind === "answer" && entry.question === "b7-approve-1" && entry.answer === "Back")).toBe(true));
    await waitFor(() => expect(within(column).queryByTestId("question-b7-approve-1")).toBeNull());
  });

  // Final review F9: a taken-over item keeps a hive cell, so its cards were hidden on the desk while Needs you counted them.
  test("a taken-over item's open card shows on the desk and its row brings it up", async () => {
    const fixture = loadFixture("reviews");
    const taken = fixture.hud.items["acme-api-482"]!;
    taken.requestedReview = { ...taken.requestedReview!, takenOver: { at: fixture.now, head: taken.requestedReview!.head } };
    taken.worker = { state: "working", port: 3482 };
    delete fixture.hud.questions["review-acme-api-482-4f1c2a9b7e3d"];
    fixture.hud.questions["acme-api-482-1"] = { kind: "choice", item: "acme-api-482", question: "Which mapper option?", recommended: null, evidence: "", options: ["Keep", "Drop"], draft: null, askedAt: fixture.now };
    mountApp({ fixture });
    await screen.findByTestId("hive");
    fireEvent.click(within(document.querySelector<HTMLElement>("[data-part=batch-chips]")!).getByRole("radio", { name: /^Reviews/ }));
    const desk = await screen.findByRole("region", { name: "Review desk" });
    const column = document.querySelector<HTMLElement>("[data-part=question]")!;
    await waitFor(() => expect(within(column).getByTestId("question-acme-api-482-1")).toBeTruthy());
    fireEvent.click(within(desk).getByRole("button", { name: /^After your answer/ }));
    // The row has a press of its own: its Worker's card.
    fireEvent.click(within(desk).getByRole("button", { name: "Show the card of api #482" }));
    expect(within(column).getByTestId("question-acme-api-482-1")).toBeTruthy();
  });

  // Final review F10: a Review card shows only under the Reviews chip, so its notification's click switches to it.
  test("a Review card's notification click under All switches to the Reviews chip and opens the card", async () => {
    const app = mountApp({ fixture: "reviews" });
    await screen.findByTestId("hive");
    fireEvent.click(within(document.querySelector<HTMLElement>("[data-part=batch-chips]")!).getByRole("radio", { name: /^All/ }));

    act(() => app.shellFake.click("review-acme-api-497-4f1c2a9b7e3d"));

    expect(await screen.findByRole("region", { name: "Review desk" })).toBeTruthy();
    const column = document.querySelector<HTMLElement>("[data-part=question]")!;
    await waitFor(() => expect(within(column).getByTestId("question-review-acme-api-497-4f1c2a9b7e3d")).toBeTruthy());
  });

  // Final fix review, Minor 3: the engine took the press's doc and refused it with a note (no card). A card another
  // device asks later is not this page's: it leaves the focus where it is.
  test("an approve n press the engine refuses with a note claims no later card's focus", async () => {
    const { app, desk } = await onDesk();
    act(() => app.transport.setReviewViews({ "acme-api-482": { lane: { inLane: true, approvesByItself: false, sending: false } } }));
    fireEvent.click(await within(desk).findByRole("button", { name: "Approve 1" }));
    const column = document.querySelector<HTMLElement>("[data-part=question]")!;
    const first = await within(column).findByTestId("question-b7-approve-1");
    const asked = loadFixture("reviews").now;
    const askedAt = new Date(asked).toISOString();
    // The card was dismissed: closed for the HUD, but the engine counts it open, so the next press is refused.
    act(() => app.transport.take([{ id: "1793534400900-dismiss-l", kind: "dismiss", question: "b7-approve-1", questionAskedAt: askedAt, at: askedAt, doneAt: askedAt, note: null }]));
    await waitFor(() => expect(within(column).queryByTestId("question-b7-approve-1")).toBeNull());
    expect(first).toBeTruthy();
    fireEvent.click(within(desk).getByRole("button", { name: "Approve 1" }));
    await waitFor(() => expect(app.transport.inbox().some((entry) => entry.kind === "batchSettings" && entry.approveLane === true && entry.note !== null)).toBe(true));
    within(desk).getByRole("button", { name: "Approve 1" }).focus();

    const pr = loadFixture("reviews").hud.items["acme-api-482"]!;
    const row = { item: "acme-api-482", repo: pr.repo, n: 482, title: pr.title, head: pr.requestedReview!.head };
    const card = { kind: "choice", item: null, question: "Approve 1 PR in the fast lane?", recommended: null, evidence: "", options: ["Back", "Confirm 1"], draft: null, lane: { rows: [row], line: "1 approval." }, askedAt };
    act(() => app.transport.apply({ questions: { "b7-approve-2": card } }));

    const later = await within(column).findByTestId("question-b7-approve-2");
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(document.activeElement).not.toBe(within(later).getByRole("button", { name: "Back · Esc" }));
  });

  test("under another chip, Open cards on names the Review cards it holds back", async () => {
    mountApp({ fixture: "reviews" });
    await screen.findByTestId("hive");
    fireEvent.click(within(document.querySelector<HTMLElement>("[data-part=batch-chips]")!).getByRole("radio", { name: /^All/ }));
    const link = await screen.findByRole("button", { name: "Open cards on: Reviews · 3" });
    fireEvent.click(link);
    expect(await screen.findByRole("region", { name: "Review desk" })).toBeTruthy();
  });
});
