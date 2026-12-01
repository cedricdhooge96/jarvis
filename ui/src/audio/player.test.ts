import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import type { SnapshotFrame } from "../protocol/generated/SnapshotFrame";
import { loadFixture } from "../transport/fixture";
import { announcementOf, createAudioPlayer, ENGAGED_KEY, IDLE_SUSPEND_MS, pickVoice, RESUME_WAIT_MS, type AudioEnvironment } from "./player";
import { defaultMyDefaults } from "../transport/fixtureViews";

function working(): SnapshotFrame {
  const fixture = loadFixture("working");
  return { rev: 1, engineVersion: "0.4.0", state: fixture.hud, inbox: fixture.inbox, hosts: [], hostCandidates: [], github: { state: "ok" }, gateway: { enabled: false, port: 18765, listening: false, error: null, pairByItself: true, devicesChangeWhatRuns: false, changes: [], channel: "loopback", tailscale: { state: { kind: "missing" }, dnsName: null, login: null, tagged: false, serve: { kind: "off" } }, asks: [], devices: [] }, classes: { c1: "haiku", c2: "sonnet", c3: "opus", c4: "fable" }, flows: {}, myDefaults: defaultMyDefaults(), repos: [], strips: {}, itemViews: {}, batchViews: {}, reports: {}, holds: [] };
}

/** A storage that keeps what it is given. */
function memoryStorage(initial: Record<string, string> = {}) {
  const values = new Map(Object.entries(initial));
  return {
    values,
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => void values.set(key, value),
  };
}

describe("announcementOf", () => {
  test("a choice card that entered is announced as one question, after a chime", () => {
    expect(announcementOf([{ kind: "card-entered", questionId: "acme-demo-101-1" }], working())).toEqual({
      chime: true,
      lines: [{ key: "questions-1", text: "Sir, one question awaits your decision." }],
    });
  });

  test("cards are told by kind: the permission prompt, then the other questions as a count", () => {
    const ids = ["acme-demo-101-1", "acme-demo-101-5", "acme-demo-101-2"];
    const events = [
      ...ids.map((questionId) => ({ kind: "card-entered" as const, questionId })),
      { kind: "questions-announced" as const, count: 3 },
    ];
    expect(announcementOf(events, working())?.lines.map(({ key }) => key)).toEqual(["permission", "questions-2"]);
  });

  // Board 6.3: a batch that is done says so by name; no clip holds a name, so the browser voice says it.
  test("a batch that is done says so by name, with no chime and no clip", () => {
    expect(announcementOf([{ kind: "batch-done", name: "epic #40" }], working())).toEqual({
      chime: false,
      lines: [{ key: null, text: "Sir, the batch epic #40 is done." }],
    });
  });

  test("Jarvis going offline says so, with no chime, after a batch's own line", () => {
    expect(announcementOf([{ kind: "went-offline" }], working())).toEqual({
      chime: false,
      lines: [{ key: "offline", text: "Sir, Jarvis is offline." }],
    });
    const both = announcementOf([{ kind: "went-offline" }, { kind: "batch-done", name: "iteration 12" }], working());
    expect(both?.lines.map(({ text }) => text)).toEqual(["Sir, the batch iteration 12 is done.", "Sir, Jarvis is offline."]);
  });

  test("flips and folds say nothing", () => {
    const events = [
      { kind: "cell-flipped" as const, itemId: "acme-demo-101", word: "WORKING" as const },
      { kind: "card-folded" as const, questionId: "acme-demo-101-1" },
    ];
    expect(announcementOf(events, working())).toBeNull();
  });
});

describe("createAudioPlayer", () => {
  // Item 8: sound is on unless the user turned it off; only a stored "false" is off.
  test("sound is on with nothing stored, and off only when the page kept it off", () => {
    // Nothing stored: on, waiting for the first gesture in a browser.
    expect(createAudioPlayer({ localStorage: memoryStorage() }).state()).toBe("waiting");
    expect(createAudioPlayer({ localStorage: memoryStorage({ [ENGAGED_KEY]: "true" }) }).state()).not.toBe("off");
    expect(createAudioPlayer({ localStorage: memoryStorage({ [ENGAGED_KEY]: "false" }) }).state()).toBe("off");
  });

  test("blocked storage reads as on, and turning it off still works for the page's life", async () => {
    const blocked = {
      getItem: () => {
        throw new Error("blocked");
      },
      setItem: () => {
        throw new Error("blocked");
      },
    };
    const player = createAudioPlayer({ localStorage: blocked });
    expect(player.state()).not.toBe("off");
    await player.setEngaged(false);
    expect(player.state()).toBe("off");
  });

  test("turning sound on keeps the choice and tells subscribers", async () => {
    const storage = memoryStorage({ [ENGAGED_KEY]: "false" });
    const player = createAudioPlayer({ localStorage: storage });
    let told = 0;
    player.subscribe(() => (told += 1));
    await player.setEngaged(true);
    expect(storage.values.get(ENGAGED_KEY)).toBe("true");
    expect(told).toBeGreaterThan(0);
  });

  test("turning sound off keeps the choice", async () => {
    const storage = memoryStorage();
    const player = createAudioPlayer({ localStorage: storage });
    await player.setEngaged(false);
    expect(storage.values.get(ENGAGED_KEY)).toBe("false");
    expect(player.state()).toBe("off");
  });

  test("a batch of transition events is said through the browser voice when no clip plays", async () => {
    const view = fakeAudioView();
    const player = await afterGesture({ ...view.environment, localStorage: engaged() });
    await player.consume([{ kind: "card-entered", questionId: "acme-demo-101-1" }], working());
    expect(view.spoken).toEqual(["Sir, one question awaits your decision."]);
  });
});

/*
 * The player's three states (Review Focus 3): `on` plays, `off` is the user's choice, and
 * `waiting` is on while a browser still blocks audio, before the first gesture unlocked it.
 */
describe("the player's state", () => {
  test("in a browser, sound on waits for the first gesture, then plays, and tells its listeners once", async () => {
    const view = fakeAudioView();
    const player = createAudioPlayer({ ...view.environment, localStorage: memoryStorage() });
    const seen: string[] = [];
    player.subscribe(() => seen.push(player.state()));
    expect(player.state()).toBe("waiting");

    await player.unlock();

    expect(player.state()).toBe("on");
    expect(seen).toEqual(["on"]);
  });

  test("an unlock the browser refuses keeps it waiting", async () => {
    const view = fakeAudioView([], { canResume: false });
    const player = createAudioPlayer({ ...view.environment, localStorage: memoryStorage() });

    await player.unlock();

    expect(player.state()).toBe("waiting");
  });

  test("with no Web Audio, the gesture's unlock is all the browser voice needs", async () => {
    const player = createAudioPlayer({ ...fakeAudioView().environment, AudioContext: undefined, localStorage: memoryStorage() });
    expect(player.state()).toBe("waiting");

    await player.unlock();

    expect(player.state()).toBe("on");
  });

  test("the native window never waits: it plays from launch", () => {
    const view = fakeAudioView();
    expect(createAudioPlayer({ ...view.environment, localStorage: memoryStorage(), canAutoplay: true }).state()).toBe("on");
  });

  test("sound turned off and on again after a gesture plays at once", async () => {
    const view = fakeAudioView();
    const player = createAudioPlayer({ ...view.environment, localStorage: memoryStorage() });
    await player.unlock();
    await player.setEngaged(false);
    expect(player.state()).toBe("off");

    await player.setEngaged(true);

    expect(player.state()).toBe("on");
  });
});

// Sound on or off is the kept choice (`jarvisHud.engaged`); nothing stored is on.

type Voice = Pick<SpeechSynthesisVoice, "name" | "lang">;
type Tone = { started: boolean };

/** A speech engine and audio contexts that record what they did. */
function fakeAudioView(voices: Voice[] = [], { canResume = true, holdSuspend = false } = {}) {
  const spoken: string[] = [];
  // A held suspend settles only when the test lets it, as a real one settles later than it is asked.
  const heldSuspends: (() => void)[] = [];
  const pendingResumes: (() => void)[] = [];
  /** How each later `resume()` answers; a test changes it after the player is made. */
  const control: { resume: "ok" | "refuse" | "pend" } = { resume: canResume ? "ok" : "refuse" };
  const voiceListeners: (() => void)[] = [];
  const speech: { voices: Voice[]; cancelled: number; last: Record<string, unknown> | null } = { voices, cancelled: 0, last: null };
  const contexts: FakeContext[] = [];
  const audioParam = () => ({
    value: 0,
    setValueAtTime() {},
    linearRampToValueAtTime() {},
    exponentialRampToValueAtTime() {},
  });
  class FakeContext {
    currentTime = 0;
    destination = {};
    state = "suspended";
    tones: Tone[] = [];
    clips: string[] = [];
    clipStarts: number[] = [];
    onstatechange: (() => void) | null = null;
    constructor() {
      contexts.push(this);
    }
    /** Moves the state and tells `onstatechange`, as a real context does. */
    become(state: string) {
      if (this.state !== state) {
        this.state = state;
        this.onstatechange?.();
      }
    }
    /** As `control.resume` says: `ok` runs, `refuse` rejects, `pend` settles only when the test lets it. */
    resume() {
      if (control.resume === "refuse") {
        return Promise.reject(new Error("not allowed"));
      }
      if (control.resume === "pend") {
        return new Promise<void>((settle) => {
          pendingResumes.push(() => {
            this.become("running");
            settle();
          });
        });
      }
      this.become("running");
      return Promise.resolve();
    }
    /** The state turns `suspended` when the suspend settles, not when it is asked (a real context's order). */
    suspend() {
      this.suspends += 1;
      if (!holdSuspend) {
        this.become("suspended");
        return Promise.resolve();
      }
      return new Promise<void>((settle) => {
        heldSuspends.push(() => {
          this.become("suspended");
          settle();
        });
      });
    }
    suspends = 0;
    createOscillator() {
      const tone: Tone = { started: false };
      this.tones.push(tone);
      return {
        type: "",
        frequency: audioParam(),
        connect: (node: unknown) => node,
        start: () => {
          tone.started = true;
        },
        stop() {},
      };
    }
    createGain() {
      return { gain: audioParam(), connect: (node: unknown) => node };
    }
    decodeAudioData(buffer: ArrayBuffer & { url?: string }) {
      return Promise.resolve({ duration: 1, url: buffer.url });
    }
    createBufferSource() {
      const clips = this.clips;
      const clipStarts = this.clipStarts;
      return {
        buffer: null as { url: string } | null,
        connect: (node: unknown) => node,
        start(when: number) {
          clips.push(this.buffer?.url ?? "?");
          clipStarts.push(when);
        },
        stop() {},
      };
    }
  }
  class FakeUtterance {
    constructor(readonly text: string) {}
  }
  const speechSynthesis = {
    speak: (utterance: FakeUtterance) => {
      spoken.push(utterance.text);
      speech.last = utterance as unknown as Record<string, unknown>;
    },
    cancel: () => {
      speech.cancelled += 1;
    },
    getVoices: () => speech.voices,
    addEventListener: (type: string, listener: () => void) => {
      if (type === "voiceschanged") {
        voiceListeners.push(listener);
      }
    },
  };
  const environment: AudioEnvironment = {
    AudioContext: FakeContext as unknown as AudioEnvironment["AudioContext"],
    SpeechSynthesisUtterance: FakeUtterance as unknown as AudioEnvironment["SpeechSynthesisUtterance"],
    speechSynthesis: speechSynthesis as unknown as SpeechSynthesis,
  };
  return {
    spoken,
    speech,
    contexts,
    environment,
    control,
    /** Lets every pending resume settle. */
    settleResumes() {
      for (const settle of pendingResumes.splice(0)) {
        settle();
      }
    },
    /** Lets every held suspend settle. */
    settleSuspends() {
      for (const settle of heldSuspends.splice(0)) {
        settle();
      }
    },
    loadVoices(loaded: Voice[]) {
      speech.voices = loaded;
      for (const listener of voiceListeners) {
        listener();
      }
    },
  };
}

/** Sound kept on, as after the sound button turned it on. */
function engaged() {
  return memoryStorage({ [ENGAGED_KEY]: "true" });
}

/** A player after the page's first gesture unlocked it: it plays (a browser says nothing before). */
async function afterGesture(environment: AudioEnvironment) {
  const player = createAudioPlayer(environment);
  await player.unlock();
  return player;
}

/** Sound kept off: the user turned it off on an earlier visit. */
function off() {
  return memoryStorage({ [ENGAGED_KEY]: "false" });
}

const DANIEL = { name: "Daniel", lang: "en-GB" } as SpeechSynthesisVoice;
const KATE = { name: "Kate", lang: "en-GB" } as SpeechSynthesisVoice;
const BRITISH_NEUTRAL = { name: "Fred", lang: "en_GB" } as SpeechSynthesisVoice;
const AMERICAN = { name: "Alex", lang: "en-US" } as SpeechSynthesisVoice;
const ONE_QUESTION = { key: "questions-1", text: "Sir, one question awaits your decision." };
const ENGAGED_LINE = { key: "engaged", text: "Audio engaged, sir." };

describe("pickVoice", () => {
  test("prefers a named British male voice", () => {
    expect(pickVoice([AMERICAN, KATE, BRITISH_NEUTRAL, DANIEL])).toBe(DANIEL);
  });

  test("falls back to a British voice that is not a known female voice", () => {
    expect(pickVoice([AMERICAN, KATE, BRITISH_NEUTRAL])).toBe(BRITISH_NEUTRAL);
  });

  test("passes over the novelty voices of macOS", () => {
    const novelty = ["Eddy", "Grandpa", "Rocko", "Reed"].map(
      (name) => ({ name: `${name} (English (United Kingdom))`, lang: "en-GB" }) as SpeechSynthesisVoice,
    );
    expect(pickVoice([...novelty, BRITISH_NEUTRAL])).toBe(BRITISH_NEUTRAL);
  });

  test("falls back to any British voice", () => {
    expect(pickVoice([AMERICAN, KATE])).toBe(KATE);
  });

  test("gives null without a British voice", () => {
    expect(pickVoice([AMERICAN])).toBeNull();
    expect(pickVoice([])).toBeNull();
  });
});

describe("announce", () => {
  test("speaks in a calm British voice", async () => {
    const view = fakeAudioView([AMERICAN, DANIEL]);

    await (await afterGesture({ ...view.environment, localStorage: engaged() })).play(ONE_QUESTION);

    expect(view.speech.last).toMatchObject({ voice: DANIEL, lang: "en-GB", rate: 0.95, pitch: 0.85, volume: 1 });
  });

  test("uses the voices that load late", async () => {
    const view = fakeAudioView([]);
    const player = await afterGesture({ ...view.environment, localStorage: engaged() });

    view.loadVoices([DANIEL]);
    await player.play(ONE_QUESTION);

    expect(view.speech.last?.["voice"]).toBe(DANIEL);
  });

  test("keeps the default voice without a British voice", async () => {
    const view = fakeAudioView([AMERICAN]);

    await createAudioPlayer({ ...view.environment, localStorage: engaged() }).play({ key: "questions-1", text: "Hello" });

    expect(view.speech.last?.["voice"]).toBeUndefined();
  });

  test("speaks every line of one announcement in order", async () => {
    const view = fakeAudioView();

    await (await afterGesture({ ...view.environment, localStorage: engaged() })).play(ENGAGED_LINE, ONE_QUESTION);

    expect(view.spoken).toEqual(["Audio engaged, sir.", "Sir, one question awaits your decision."]);
    expect(view.speech.cancelled).toBe(1);
  });

  test("cancels a queued announcement before a new one", async () => {
    const view = fakeAudioView();
    const player = await afterGesture({ ...view.environment, localStorage: engaged() });

    await player.play({ key: "questions-1", text: "First" });
    await player.play({ key: "questions-1", text: "Second" });

    expect(view.speech.cancelled).toBe(2);
    expect(view.spoken).toEqual(["First", "Second"]);
  });

  test("speaks the text when Engage is on", async () => {
    const view = fakeAudioView();

    await (await afterGesture({ ...view.environment, localStorage: engaged() })).play(ONE_QUESTION);

    expect(view.spoken).toEqual(["Sir, one question awaits your decision."]);
  });

  test("stays silent when sound is off", async () => {
    const view = fakeAudioView();

    await createAudioPlayer({ ...view.environment, localStorage: off() }).play(ONE_QUESTION);

    expect(view.spoken).toEqual([]);
  });

  test("stays silent without speech synthesis", async () => {
    const withoutSpeech = { ...fakeAudioView().environment, speechSynthesis: undefined };

    await expect(createAudioPlayer({ ...withoutSpeech, localStorage: engaged() }).play({ key: "questions-1", text: "Hello" })).resolves.toBeUndefined();
  });
});

describe("announce with clips", () => {
  const CLIPS_URL = "https://hud.example/clips.json";
  const CLIP_URL = "https://hud.example/clips/questions-1.mp4";

  function clipView({
    manifest = { "questions-1": "clips/questions-1.mp4" } as Record<string, string>,
    manifestStatus = 200 as number | "throw",
    clipFails = false,
  } = {}) {
    const view = fakeAudioView();
    const fetched: string[] = [];
    const fetchClip = (url: string) => {
      fetched.push(url);
      if (url === CLIPS_URL) {
        if (manifestStatus === "throw") {
          return Promise.reject(new TypeError("network down"));
        }
        return Promise.resolve({ ok: manifestStatus === 200, json: () => Promise.resolve(manifest) } as Response);
      }
      if (clipFails) {
        return Promise.reject(new TypeError("clip not fetched"));
      }
      return Promise.resolve({
        ok: true,
        arrayBuffer: () => Promise.resolve(Object.assign(new ArrayBuffer(8), { url })),
      } as unknown as Response);
    };
    return { ...view, fetched, environment: { ...view.environment, fetch: fetchClip, clipsUrl: CLIPS_URL } };
  }

  async function engagedAudio(view: ReturnType<typeof clipView>) {
    const player = createAudioPlayer({ ...view.environment, localStorage: engaged() });
    await player.unlock();
    return player;
  }

  test("in the native window, a first line before any click is the clip, not the browser voice", async () => {
    const view = clipView();
    const player = createAudioPlayer({ ...view.environment, localStorage: engaged(), canAutoplay: true });

    await player.play(ONE_QUESTION);

    expect(view.contexts[0]?.clips).toEqual([CLIP_URL]);
    expect(view.spoken).toEqual([]);
  });

  // The performance regression of 3c: a context resumed at launch kept WebKitGTK's audio thread busy forever.
  test("in the native window, an engaged player runs no audio context at launch, and still says it is on", async () => {
    const view = clipView();
    const player = createAudioPlayer({ ...view.environment, localStorage: engaged(), canAutoplay: true });
    await Promise.resolve();

    expect(view.contexts.filter((context) => context.state === "running")).toEqual([]);
    expect(player.state()).toBe("on");
  });

  // Review of Task 8: the button says "waiting" then, so the browser voice says nothing either.
  test("in a browser, nothing plays before the first gesture, not even the browser voice", async () => {
    const view = clipView();
    const player = createAudioPlayer({ ...view.environment, localStorage: engaged() });

    await player.play(ONE_QUESTION);

    expect(player.state()).toBe("waiting");
    expect(view.contexts).toEqual([]);
    expect(view.spoken).toEqual([]);
  });

  test("plays the clip of the key and stays off speech synthesis", async () => {
    const view = clipView();
    const player = await engagedAudio(view);

    await player.play(ONE_QUESTION);

    expect(view.contexts[0]?.clips).toEqual([CLIP_URL]);
    expect(view.spoken).toEqual([]);
  });

  test("plays the clips of several lines one after the other", async () => {
    const view = clipView({ manifest: { engaged: "clips/engaged.mp4", "questions-1": "clips/questions-1.mp4" } });
    const player = await engagedAudio(view);

    await player.play(ENGAGED_LINE, ONE_QUESTION);

    const context = view.contexts[0];
    expect(context?.clips).toEqual(["https://hud.example/clips/engaged.mp4", CLIP_URL]);
    expect(context?.clipStarts).toEqual([0, 1]);
    expect(view.spoken).toEqual([]);
  });

  test("speaks all lines when one line has no clip", async () => {
    const view = clipView();
    const player = await engagedAudio(view);

    await player.play(ENGAGED_LINE, ONE_QUESTION);

    expect(view.contexts[0]?.clips).toEqual([]);
    expect(view.spoken).toEqual(["Audio engaged, sir.", "Sir, one question awaits your decision."]);
  });

  test("speaks the text for a key without a clip", async () => {
    const view = clipView();
    const player = await engagedAudio(view);

    await player.play({ key: "no-decisions", text: "Sir, no decisions await." });

    expect(view.contexts[0]?.clips).toEqual([]);
    expect(view.spoken).toEqual(["Sir, no decisions await."]);
  });

  test("speaks the text when the clip list cannot load", async () => {
    for (const manifestStatus of [404, "throw"] as const) {
      const view = clipView({ manifestStatus });
      const player = await engagedAudio(view);

      await player.play(ONE_QUESTION);

      expect(view.spoken, String(manifestStatus)).toEqual(["Sir, one question awaits your decision."]);
    }
  });

  test("lets a second announcement cancel the clips of the first", async () => {
    const view = clipView({ manifest: { engaged: "clips/engaged.mp4", "questions-1": "clips/questions-1.mp4" } });
    const player = await engagedAudio(view);

    const first = player.play(ENGAGED_LINE);
    const second = player.play(ONE_QUESTION);
    await Promise.all([first, second]);

    expect(view.contexts[0]?.clips).toEqual([CLIP_URL]);
    expect(view.spoken).toEqual([]);
  });

  test("refuses a clip list with a value that is not an mp4 path", async () => {
    const errors = vi.spyOn(console, "error").mockImplementation(() => {});
    const view = clipView({ manifest: { "questions-1": "clips/questions-1.m4a" } });
    const player = await engagedAudio(view);

    await player.play(ONE_QUESTION);

    expect(errors).toHaveBeenCalledTimes(1);
    expect(String(errors.mock.calls[0]?.[0])).toMatch(/clips\.json/);
    expect(view.spoken).toEqual(["Sir, one question awaits your decision."]);
  });

  test("plays nothing while sound is off", async () => {
    const view = clipView();
    const player = createAudioPlayer({ ...view.environment, localStorage: off() });

    await player.play(ONE_QUESTION);

    expect(view.contexts).toEqual([]);
    expect(view.spoken).toEqual([]);
  });

  /*
   * The context runs only while something plays: it is suspended once the last sound it scheduled
   * has ended and `IDLE_SUSPEND_MS` passed, and resumed before the next one. Sound stays `on` all
   * the while: an idle suspend is the player's own, never a browser's block (Review Focus 3).
   */
  describe("the audio context at rest", () => {
    beforeEach(() => {
      vi.useFakeTimers();
    });
    afterEach(() => {
      vi.useRealTimers();
    });

    /** Moves the context's clock and the page's timers on by `seconds`. */
    async function pass(context: { currentTime: number } | undefined, seconds: number) {
      if (context) {
        context.currentTime += seconds;
      }
      await vi.advanceTimersByTimeAsync(seconds * 1000);
    }

    test("the context is suspended once the clip has ended and the idle delay passed, and sound still says on", async () => {
      const view = clipView();
      const player = createAudioPlayer({ ...view.environment, localStorage: engaged(), canAutoplay: true });
      const told: string[] = [];
      player.subscribe(() => told.push(player.state()));

      await player.play(ONE_QUESTION);
      const context = view.contexts[0];
      expect(context?.state).toBe("running");

      await pass(context, 1 + IDLE_SUSPEND_MS / 1000);

      expect(context?.state).toBe("suspended");
      expect(player.state()).toBe("on");
      expect(told).toEqual([]);
    });

    test("nothing is suspended while a clip still plays", async () => {
      const view = clipView({ manifest: { engaged: "clips/engaged.mp4", "questions-1": "clips/questions-1.mp4" } });
      const player = createAudioPlayer({ ...view.environment, localStorage: engaged(), canAutoplay: true });

      // Two clips of 1 s each: the second ends at 2 s on the context's clock. The idle timer fires
      // while the clock lags (a device that started late is at 1.5 s), so it must look again.
      await player.play(ENGAGED_LINE, ONE_QUESTION);
      const context = view.contexts[0];
      if (context) {
        context.currentTime = 1.5;
      }
      await vi.advanceTimersByTimeAsync(2000 + IDLE_SUSPEND_MS);

      expect(context?.state).toBe("running");
      expect(context?.suspends).toBe(0);

      await pass(context, 0.5 + IDLE_SUSPEND_MS / 1000);
      expect(context?.state).toBe("suspended");
    });

    test("a line after the rest resumes the context and plays its clip, not the browser voice", async () => {
      const view = clipView();
      const player = createAudioPlayer({ ...view.environment, localStorage: engaged(), canAutoplay: true });
      await player.play(ONE_QUESTION);
      const context = view.contexts[0];
      await pass(context, 1 + IDLE_SUSPEND_MS / 1000);
      expect(context?.state).toBe("suspended");

      await player.play(ONE_QUESTION);

      expect(context?.state).toBe("running");
      expect(context?.clips).toEqual([CLIP_URL, CLIP_URL]);
      expect(view.spoken).toEqual([]);
    });

    // A gesture-less resume after the page's own suspend is unproven on a phone browser: a tab keeps its context.
    test("in a browser tab, the context its first gesture started keeps running, as before the rest", async () => {
      const view = clipView();
      const player = createAudioPlayer({ ...view.environment, localStorage: engaged() });
      await player.unlock();
      const context = view.contexts[0];

      await player.chimeAndPlay(ONE_QUESTION);
      await pass(context, 10 + IDLE_SUSPEND_MS / 1000);

      expect(context?.state).toBe("running");
      expect(context?.suspends).toBe(0);
      expect(context?.tones.length).toBeGreaterThan(0);
      expect(context?.clips).toEqual([CLIP_URL]);
    });

    test("a resume refused after the rest leaves the line to the browser voice, sound still on", async () => {
      const view = clipView();
      const player = createAudioPlayer({ ...view.environment, localStorage: engaged(), canAutoplay: true });
      await player.play(ONE_QUESTION);
      const context = view.contexts[0];
      await pass(context, 1 + IDLE_SUSPEND_MS / 1000);
      view.control.resume = "refuse";

      await player.play(ONE_QUESTION);

      expect(view.spoken).toEqual([ONE_QUESTION.text]);
      expect(player.state()).toBe("on");
    });

    test("a resume that never settles gives up after RESUME_WAIT_MS: the line goes to the browser voice and nothing stays held", async () => {
      const view = clipView();
      const player = createAudioPlayer({ ...view.environment, localStorage: engaged(), canAutoplay: true });
      await player.play(ONE_QUESTION);
      const context = view.contexts[0];
      await pass(context, 1 + IDLE_SUSPEND_MS / 1000);
      view.control.resume = "pend";

      const playing = player.play(ONE_QUESTION);
      await vi.advanceTimersByTimeAsync(RESUME_WAIT_MS);
      await playing;
      expect(view.spoken).toEqual([ONE_QUESTION.text]);

      // The late resume runs the context with nothing to play: it rests again.
      view.settleResumes();
      await pass(context, IDLE_SUSPEND_MS / 1000);
      expect(context?.state).toBe("suspended");

      // Nothing was left holding the player: the next line resumes and plays its clip.
      view.control.resume = "ok";
      await player.play(ONE_QUESTION);
      expect(context?.clips).toEqual([CLIP_URL, CLIP_URL]);
    });

    test("a context that resumes by itself rests again", async () => {
      const view = clipView();
      const player = createAudioPlayer({ ...view.environment, localStorage: engaged(), canAutoplay: true });
      await player.play(ONE_QUESTION);
      const context = view.contexts[0];
      await pass(context, 1 + IDLE_SUSPEND_MS / 1000);
      expect(context?.suspends).toBe(1);

      context?.become("running");
      await pass(context, IDLE_SUSPEND_MS / 1000);

      expect(context?.state).toBe("suspended");
      expect(context?.suspends).toBe(2);
    });

    test("a mute while the resume is slow plays no chime", async () => {
      const view = clipView();
      const player = createAudioPlayer({ ...view.environment, localStorage: engaged(), canAutoplay: true });
      view.control.resume = "pend";

      const chiming = player.chimeAndPlay();
      await vi.advanceTimersByTimeAsync(0);
      await player.setEngaged(false);
      view.settleResumes();
      await chiming;

      expect(view.contexts[0]?.tones).toHaveLength(0);
    });

    test("two chimes asked during one slow resume play once", async () => {
      const view = clipView();
      const player = createAudioPlayer({ ...view.environment, localStorage: engaged(), canAutoplay: true });
      view.control.resume = "pend";

      const first = player.chimeAndPlay();
      const second = player.chimeAndPlay();
      await vi.advanceTimersByTimeAsync(0);
      view.settleResumes();
      await Promise.all([first, second]);

      expect(view.contexts).toHaveLength(1);
      expect(view.contexts[0]?.tones).toHaveLength(2);
    });

    test("two lines asked at once after the rest wake one context, the second heard, and it rests again", async () => {
      const view = clipView({ manifest: { engaged: "clips/engaged.mp4", "questions-1": "clips/questions-1.mp4" } });
      const player = createAudioPlayer({ ...view.environment, localStorage: engaged(), canAutoplay: true });
      await player.play(ONE_QUESTION);
      const context = view.contexts[0];
      await pass(context, 1 + IDLE_SUSPEND_MS / 1000);

      await Promise.all([player.play(ENGAGED_LINE), player.play(ONE_QUESTION)]);

      expect(view.contexts).toHaveLength(1);
      expect(context?.state).toBe("running");
      expect(context?.clips).toEqual([CLIP_URL, CLIP_URL]);
      await pass(context, 1 + IDLE_SUSPEND_MS / 1000);
      expect(context?.state).toBe("suspended");
    });

    test("sound turned off and on again within the idle delay plays at once, and rests after", async () => {
      const view = clipView();
      const player = createAudioPlayer({ ...view.environment, localStorage: engaged(), canAutoplay: true });
      await player.play(ONE_QUESTION);
      const context = view.contexts[0];

      await player.setEngaged(false);
      await pass(context, 1 + IDLE_SUSPEND_MS / 1000);
      expect(context?.state).toBe("suspended");

      await player.setEngaged(true);
      await player.play(ONE_QUESTION);

      expect(context?.clips).toEqual([CLIP_URL, CLIP_URL]);
      expect(context?.state).toBe("running");
      await pass(context, 1 + IDLE_SUSPEND_MS / 1000);
      expect(context?.state).toBe("suspended");
    });

    // Only the native window resumes with no gesture: a tab speaks at once, as before the rest.
    test("in a browser tab, a context that stopped by itself leaves the line to the browser voice at once", async () => {
      const view = clipView();
      const player = createAudioPlayer({ ...view.environment, localStorage: engaged() });
      await player.unlock();
      view.contexts[0]?.become("suspended");
      view.control.resume = "pend";

      void player.play(ONE_QUESTION);
      await vi.advanceTimersByTimeAsync(0);

      expect(view.spoken).toEqual([ONE_QUESTION.text]);
    });

    test("a clip that does not decode is said by the browser voice, and the context still rests", async () => {
      const view = clipView({ clipFails: true });
      const player = createAudioPlayer({ ...view.environment, localStorage: engaged(), canAutoplay: true });

      await player.play(ONE_QUESTION);
      await pass(view.contexts[0], IDLE_SUSPEND_MS / 1000);

      expect(view.spoken).toEqual([ONE_QUESTION.text]);
      expect(view.contexts[0]?.state).toBe("suspended");
    });

    test("a chime alone is followed by the rest once its notes have ended", async () => {
      const view = clipView();
      const player = createAudioPlayer({ ...view.environment, localStorage: engaged(), canAutoplay: true });

      await player.chimeAndPlay();
      const context = view.contexts[0];
      expect(context?.tones.length).toBeGreaterThan(0);

      await pass(context, 1 + IDLE_SUSPEND_MS / 1000);
      expect(context?.state).toBe("suspended");
    });

    test("a line asked while the suspend is still settling ends up running and heard", async () => {
      const view = clipView();
      const held = fakeAudioView([], { holdSuspend: true });
      const environment = { ...view.environment, AudioContext: held.environment.AudioContext };
      const player = createAudioPlayer({ ...environment, localStorage: engaged(), canAutoplay: true });
      await player.play(ONE_QUESTION);
      const context = held.contexts[0];
      await pass(context, 1 + IDLE_SUSPEND_MS / 1000);
      expect(context?.suspends).toBe(1);

      const playing = player.play(ONE_QUESTION);
      await vi.advanceTimersByTimeAsync(0);
      held.settleSuspends();
      await playing;

      expect(context?.state).toBe("running");
      expect(context?.clips).toEqual([CLIP_URL, CLIP_URL]);
    });

    test("sound turned off leaves the context suspended once its last sound has ended", async () => {
      const view = clipView();
      const player = createAudioPlayer({ ...view.environment, localStorage: engaged(), canAutoplay: true });
      await player.play(ONE_QUESTION);
      const context = view.contexts[0];

      await player.setEngaged(false);
      await pass(context, 1 + IDLE_SUSPEND_MS / 1000);

      expect(context?.state).toBe("suspended");
      expect(player.state()).toBe("off");
    });

    test("a browser that refuses the first resume still waits for the gesture, and runs nothing", async () => {
      const view = fakeAudioView([], { canResume: false });
      const player = createAudioPlayer({ ...view.environment, localStorage: engaged() });

      await player.unlock();
      await player.chimeAndPlay(ONE_QUESTION);
      await pass(view.contexts[0], IDLE_SUSPEND_MS / 1000);

      expect(player.state()).toBe("waiting");
      expect(view.contexts[0]?.state).toBe("suspended");
      expect(view.contexts[0]?.tones).toHaveLength(0);
      expect(view.spoken).toEqual([]);
    });
  });
});

describe("chime", () => {
  test("plays generated tones after the Engage gesture", async () => {
    const view = fakeAudioView();
    const player = createAudioPlayer({ ...view.environment, localStorage: engaged() });

    await player.unlock();
    await player.chimeAndPlay();

    expect(view.contexts).toHaveLength(1);
    expect(view.contexts[0]?.state).toBe("running");
    expect(view.contexts[0]?.tones.length).toBeGreaterThan(0);
    expect(view.contexts[0]?.tones.every((tone) => tone.started)).toBe(true);
  });

  test("opens no audio context outside the Engage gesture", async () => {
    const view = fakeAudioView();

    await createAudioPlayer({ ...view.environment, localStorage: engaged() }).chimeAndPlay();

    expect(view.contexts).toHaveLength(0);
  });

  test("plays nothing while the audio context stays suspended", async () => {
    const view = fakeAudioView([], { canResume: false });
    const player = createAudioPlayer({ ...view.environment, localStorage: engaged() });

    await player.unlock();
    await player.chimeAndPlay();

    expect(view.contexts[0]?.state).toBe("suspended");
    expect(view.contexts[0]?.tones).toHaveLength(0);
  });

  test("plays nothing while sound is off", async () => {
    const view = fakeAudioView();
    const player = createAudioPlayer({ ...view.environment, localStorage: off() });

    await player.unlock();
    await player.chimeAndPlay();

    expect(view.contexts).toHaveLength(0);
  });

  test("reuses one audio context", async () => {
    const view = fakeAudioView();
    const player = createAudioPlayer({ ...view.environment, localStorage: engaged() });

    await player.unlock();
    await player.unlock();
    await player.chimeAndPlay();

    expect(view.contexts).toHaveLength(1);
  });

  test("stays silent without Web Audio", async () => {
    const withoutWebAudio = { ...fakeAudioView().environment, AudioContext: undefined };
    const player = createAudioPlayer({ ...withoutWebAudio, localStorage: engaged() });

    await player.unlock();
    await expect(player.chimeAndPlay()).resolves.toBeUndefined();
  });
});
