import { act, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import { createAudioPlayer, ENGAGED_KEY, type AudioEnvironment } from "../audio/player";
import type { EngineStatus } from "../protocol/generated/EngineStatus";
import type { ErrorCode } from "../protocol/generated/ErrorCode";
import type { Fixture } from "../protocol/generated/Fixture";
import { mountApp, nextFrames, openSettings, SAMPLES, seeded, seedWith, unmountAll, wakeAt } from "./test-support";

/*
 * The audio, the add tile's clip trigger and the permission prompt's line, on
 * the App with the real player: a speech engine that
 * records each sentence stands in for the browser's, and no clip list loads, so every line is
 * spoken.
 */

afterEach(() => {
  unmountAll();
  window.localStorage.removeItem(ENGAGED_KEY);
});

/** The sample run, item 101 and its open choice Question 101-1. */
const SEED = seedWith();

/** The browser voice, recording what it says. */
function speechSpy(): { spoken: string[]; environment: AudioEnvironment } {
  const spoken: string[] = [];
  class Utterance {
    constructor(readonly text: string) {}
  }
  const speechSynthesis = {
    speak: (utterance: Utterance) => void spoken.push(utterance.text),
    cancel() {},
    getVoices: () => [],
    addEventListener() {},
  };
  return {
    spoken,
    environment: {
      speechSynthesis: speechSynthesis as unknown as SpeechSynthesis,
      SpeechSynthesisUtterance: Utterance as unknown as AudioEnvironment["SpeechSynthesisUtterance"],
      localStorage: window.localStorage,
    },
  };
}

function mountSpoken(fixture: Fixture, options: { status?: EngineStatus; failNext?: ErrorCode } = {}) {
  const { spoken, environment } = speechSpy();
  const app = mountApp({ fixture, ...options, player: createAudioPlayer(environment) });
  return { spoken, ...app };
}

/** Mounts with sound kept on from an earlier visit, as after a reload. */
function mountEngagedFromStorage(fixture: Fixture, options: { status?: EngineStatus } = {}) {
  window.localStorage.setItem(ENGAGED_KEY, "true");
  return mountSpoken(fixture, options);
}

/** Mounts with sound kept off: the user turned it off on an earlier visit (item 8: nothing stored is on). */
function mountMuted(fixture: Fixture) {
  window.localStorage.setItem(ENGAGED_KEY, "false");
  return mountSpoken(fixture);
}

/** Presses the sound button: in a browser before the first gesture (on, waiting) it starts the sound, on it mutes. */
async function engage() {
  await userEvent.click(await screen.findByTestId("sound"));
}

/** Mounted, the waiting sound started by its button and its own lines said, then nothing heard yet. */
async function engagedMount(fixture: Fixture, options: { failNext?: ErrorCode } = {}) {
  const mounted = mountSpoken(fixture, options);
  await engage();
  await waitFor(() => expect(mounted.spoken.length).toBeGreaterThan(0));
  mounted.spoken.length = 0;
  return mounted;
}

/** The store took the snapshot and the event pump ran. */
async function settled() {
  await nextFrames();
  await nextFrames();
}

/** A confirm Question 101-2 asked now. */
async function addQuestion(app: ReturnType<typeof mountSpoken>) {
  await act(async () => app.transport.apply({ questions: { "acme-demo-101-2": { ...SAMPLES.confirm, askedAt: wakeAt(0) } } }));
  await settled();
}

/** The first option of the open choice Question 101-1. */
function firstOption(): HTMLElement {
  const option = screen.getByTestId("question-acme-demo-101-1").querySelector<HTMLElement>('[data-action="answer"][data-option="0"]');
  if (!option) {
    throw new Error("no option 0 on 101-1");
  }
  return option;
}

const STOPPED_ENGINE: EngineStatus = { state: "stopped", message: "store.json is unreadable", stderrTail: [] };

describe("audio", () => {
  test("announces a new question once Engage is on", async () => {
    const app = await engagedMount(SEED);

    await addQuestion(app);
    await act(async () => app.transport.apply({ items: { "acme-demo-102": { ...SAMPLES.item, n: 102 } } }));
    await settled();

    expect(app.spoken).toEqual(["Sir, one question awaits your decision."]);
  });

  test("stays silent while sound is kept off", async () => {
    const app = mountMuted(SEED);
    await screen.findByTestId("hive");

    await addQuestion(app);

    expect(app.spoken).toEqual([]);
  });

  test("does not announce the questions of the first snapshot", async () => {
    const app = mountEngagedFromStorage(SEED);
    await screen.findByTestId("hive");
    await settled();

    expect(app.spoken).toEqual([]);
  });

  test("announces the waiting questions when the sound button starts the sound", async () => {
    const app = mountSpoken(SEED);

    await engage();

    await waitFor(() => expect(app.spoken).toEqual(["Audio engaged, sir.", "Sir, one question awaits your decision."]));
  });

  test("says that no decision waits when the sound starts without a question", async () => {
    const app = mountSpoken(seeded());

    await engage();

    await waitFor(() => expect(app.spoken).toEqual(["Audio engaged, sir.", "Sir, no decisions await."]));
  });

  describe("after a reload with Engage stored on", () => {
    /** An audio context that counts the notes it starts, and no voice. */
    function chimeSpy(): { notes: string[]; environment: AudioEnvironment } {
      const notes: string[] = [];
      const ramp = () => undefined;
      class FakeAudioContext {
        state = "suspended";
        currentTime = 0;
        destination = {};
        resume() {
          this.state = "running";
          return Promise.resolve();
        }
        suspend() {
          this.state = "suspended";
          return Promise.resolve();
        }
        createOscillator() {
          return { type: "", frequency: { value: 0 }, connect: (node: unknown) => node, start: () => void notes.push("note"), stop() {} };
        }
        createGain() {
          return {
            gain: { setValueAtTime: ramp, linearRampToValueAtTime: ramp, exponentialRampToValueAtTime: ramp },
            connect: (node: unknown) => node,
          };
        }
      }
      return {
        notes,
        environment: { AudioContext: FakeAudioContext as unknown as AudioEnvironment["AudioContext"], localStorage: window.localStorage },
      };
    }

    function mountChiming() {
      window.localStorage.setItem(ENGAGED_KEY, "true");
      const { notes, environment } = chimeSpy();
      return { notes, ...mountApp({ fixture: SEED, player: createAudioPlayer(environment) }) };
    }

    test("chimes for a new question after the first click", async () => {
      const app = mountChiming();

      await userEvent.click(await screen.findByTestId("hex-acme-demo-101"));
      await settled();
      await act(async () => app.transport.apply({ questions: { "acme-demo-101-2": { ...SAMPLES.confirm, askedAt: wakeAt(0) } } }));
      await settled();

      expect(app.notes.length).toBeGreaterThan(0);
    });

    test("chimes for a new question after the first key press", async () => {
      const app = mountChiming();
      (await screen.findByTestId("hex-acme-demo-101")).focus();

      await userEvent.keyboard("{Shift}");
      await settled();
      await act(async () => app.transport.apply({ questions: { "acme-demo-101-2": { ...SAMPLES.confirm, askedAt: wakeAt(0) } } }));
      await settled();

      expect(app.notes.length).toBeGreaterThan(0);
    });

    test("a remote tab shows a new Question's banner at once, and chimes only after the first gesture", async () => {
      window.localStorage.setItem(ENGAGED_KEY, "true");
      const { notes, environment } = chimeSpy();
      const app = mountApp({ fixture: SEED, player: createAudioPlayer(environment), role: "remote" });
      await screen.findByTestId("hive");
      await settled();

      await act(async () => app.transport.apply({ questions: { "acme-demo-101-2": { ...SAMPLES.confirm, askedAt: wakeAt(0) } } }));
      await settled();
      expect(screen.getByTestId("question-alert").textContent).toContain("A new Question waits for you.");
      expect(notes).toEqual([]);

      await userEvent.click(screen.getByRole("button", { name: "Dismiss" }));
      expect(screen.queryByTestId("question-alert")).toBeNull();
      await act(async () => app.transport.apply({ questions: { "acme-demo-101-3": { ...SAMPLES.confirm, askedAt: wakeAt(0) } } }));
      await settled();
      expect(notes.length).toBeGreaterThan(0);
      expect(screen.getByTestId("question-alert").textContent).toContain("A new Question waits for you.");
    });

    test("a remote tab's banner counts no more than the open Questions, and goes once none is open", async () => {
      const app = mountApp({ fixture: SEED, role: "remote" });
      await screen.findByTestId("hive");
      await settled();
      await act(async () => app.transport.apply({ questions: { "acme-demo-101-2": { ...SAMPLES.confirm, askedAt: wakeAt(0) } } }));
      await settled();
      expect(screen.getByTestId("question-alert")).toBeTruthy();

      const yes = screen.getByTestId("question-acme-demo-101-2").querySelector<HTMLElement>('[data-action="answer"][data-option="0"]');
      if (!yes) {
        throw new Error("no option 0 on 101-2");
      }
      await userEvent.click(yes);
      await settled();
      // 101-1, the seed's own Question, still waits.
      expect(screen.getByTestId("question-alert").textContent).toContain("A new Question waits for you.");

      await userEvent.click(firstOption());
      await settled();
      expect(screen.queryByTestId("question-alert")).toBeNull();
    });

    test("the desktop shows no new-Question banner: its notifications tell it", async () => {
      const app = mountChiming();
      await screen.findByTestId("hive");
      await settled();
      await act(async () => app.transport.apply({ questions: { "acme-demo-101-2": { ...SAMPLES.confirm, askedAt: wakeAt(0) } } }));
      await settled();
      expect(screen.queryByTestId("question-alert")).toBeNull();
    });

    test("stays without a chime until the first gesture", async () => {
      const app = mountChiming();
      await screen.findByTestId("hive");
      await settled();

      await act(async () => app.transport.apply({ questions: { "acme-demo-101-2": { ...SAMPLES.confirm, askedAt: wakeAt(0) } } }));
      await settled();

      expect(app.notes).toEqual([]);
    });
  });

  describe("clip triggers", () => {
    test("notes a sent answer", async () => {
      const app = await engagedMount(SEED);

      await userEvent.click(firstOption());

      await waitFor(() => expect(app.spoken).toEqual(["Noted, sir."]));
    });

    test("says nothing for a refused answer", async () => {
      const app = await engagedMount(SEED, { failNext: "invalid" });

      await userEvent.click(firstOption());
      await screen.findByTestId("banner");
      await settled();

      expect(app.spoken).toEqual([]);
    });

    // Board 6.3: a batch that becomes done is told by name, through the browser voice (no clip holds a name).
    test("says a batch is done, by name, when it becomes done", async () => {
      const app = await engagedMount(SEED);

      await act(async () => app.transport.apply({ workspace: { batches: { run: { state: "done", name: "epic #40" } } } }));
      await settled();

      expect(app.spoken).toEqual(["Sir, the batch epic #40 is done."]);
    });

    test("says nothing when the user closes a batch", async () => {
      const app = await engagedMount(SEED);

      await act(async () => app.transport.apply({ workspace: { batches: { run: { state: "closed" } } } }));
      await settled();

      expect(app.spoken).toEqual([]);
    });

    test("says nothing for a batch that is closed on the first snapshot", async () => {
      const app = mountEngagedFromStorage(seedWith({ batch: { ...SAMPLES.batch, state: "stopped" } }));
      await screen.findByTestId("hive");
      await settled();

      expect(app.spoken).toEqual([]);
    });

    test("says Jarvis is offline once when the HUD turns offline", async () => {
      // The app's offline is the engine going down under a snapshot (Ruling 39).
      const app = await engagedMount(SEED);

      act(() => app.transport.emitStatus(STOPPED_ENGINE));
      await settled();
      act(() => app.transport.emitStatus({ ...STOPPED_ENGINE, message: "still unreadable" }));
      await act(async () => app.transport.apply({ items: { "acme-demo-101": { next: "waits" } } }));
      await settled();

      expect(app.spoken).toEqual(["Sir, Jarvis is offline."]);
    });

    test("says nothing for a run that is offline on the first snapshot", async () => {
      const app = mountEngagedFromStorage(SEED, { status: STOPPED_ENGINE });
      await screen.findByTestId("offline");
      // The first status and snapshot reach the store before the pump subscribes, so whatever
      // they queued is drained only with the next snapshot: one more snapshot brings it out.
      await act(async () => app.transport.apply({ items: { "acme-demo-101": { next: "waits" } } }));
      await settled();

      expect(app.spoken).toEqual([]);
    });

    test("says nothing while sound is kept off", async () => {
      const app = mountMuted(SEED);
      await screen.findByTestId("hive");

      await act(async () =>
        app.transport.apply({
          workspace: { batches: { run: { state: "closed" } } },
          questions: { "acme-demo-101-4": { ...SAMPLES.text, askedAt: wakeAt(0) } },
        }),
      );
      await settled();

      expect(app.spoken).toEqual([]);
    });
  });

  test("stays silent when the sound button mutes it", async () => {
    const app = await engagedMount(SEED);

    await engage();
    await settled();

    expect(app.spoken).toEqual([]);
    expect(screen.getByTestId("sound").getAttribute("aria-pressed")).toBe("false");
  });
});

describe("add tile", () => {
  test("says noted after a request when Engage is on", async () => {
    const app = await engagedMount(SEED);

    await userEvent.click(screen.getByTestId("hex-add"));
    await userEvent.click(screen.getByRole("tab", { name: "Describe" }));
    await userEvent.type(screen.getByRole("textbox", { name: "Describe the work" }), "#130");
    await userEvent.click(screen.getByRole("button", { name: "Add" }));

    await waitFor(() => expect(app.spoken).toEqual(["Noted, sir."]));
  });
});

describe("settings", () => {
  test("says noted after the settings are applied when Engage is on", async () => {
    // It says it as every sent doc does.
    const app = await engagedMount(SEED);

    await openSettings("repositories");
    await userEvent.click(screen.getByRole("tab", { name: "Models" }));
    await userEvent.click(within(document.querySelector<HTMLElement>("[data-setting=workerFloor]")!).getByRole("radio", { name: "sonnet, medium" }));
    await userEvent.click(document.querySelector<HTMLElement>("[data-part=apply-bar] [data-action=apply-settings]")!);

    await waitFor(() => expect(app.spoken).toEqual(["Noted, sir."]));
  });
});

describe("permission", () => {
  test("says its own line when a new permission prompt arrives", async () => {
    const app = await engagedMount(SEED);

    await act(async () => app.transport.apply({ questions: { "acme-demo-101-5": { ...SAMPLES.permission, askedAt: wakeAt(0) } } }));
    await settled();

    expect(app.spoken).toEqual(["Sir, a worker asks your permission."]);
  });
});
