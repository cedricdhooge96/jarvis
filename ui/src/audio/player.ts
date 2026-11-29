import { isTauri } from "@tauri-apps/api/core";
import type { QuestionId } from "../protocol/generated/QuestionId";
import type { SnapshotFrame } from "../protocol/generated/SnapshotFrame";
import { announcementKey, batchDoneLine, questionAnnouncement, spokenLine } from "../model/spoken";
import type { QuestionKind } from "../model/question";
import { readStored, safeStorage, writeStored, type KeyValueStorage } from "../store/stored";
import type { TransitionEvent } from "../store/transitions";

/*
 * The HUD's voice: a two-note chime and spoken lines. A line plays its clip from `clips.json`
 * (in `ui/public/`; `clips.test.ts` says where the generator is), else
 * the browser's voice says its text. Sound is on unless the user turned it off (item 8): the
 * choice is kept in `localStorage` (`jarvisHud.engaged`), and only a stored `false` is off.
 */

/** A line Jarvis says: the clip key in `clips.json` and the sentence the browser voice says without it. */
export type SpokenLine = { key: string | null; text: string };

/** What the player says for one batch of transition events: its lines, and whether a chime leads them. */
export type Announcement = { chime: boolean; lines: SpokenLine[] };

/**
 * What the sound button shows: `off`, the user's choice; `on`, sound plays; `waiting`, sound is on
 * but a browser still blocks it until the page's first gesture unlocks it (never in the native window).
 */
export type SoundState = "off" | "waiting" | "on";

export interface AudioPlayer {
  /** The sound's state; a valid `useSyncExternalStore` snapshot. */
  state(): SoundState;
  /** Called whenever `state()` changes. */
  subscribe(listener: () => void): () => void;
  /** Engages or silences audio and keeps the choice; engaging (inside a click) unlocks playback. */
  setEngaged(engaged: boolean): Promise<void>;
  /** Unlocks playback; call it in a user gesture. */
  unlock(): Promise<void>;
  /** Says `lines` in order, cutting off what was playing. */
  play(...lines: SpokenLine[]): Promise<void>;
  /** The chime, then `lines`. */
  chimeAndPlay(...lines: SpokenLine[]): Promise<void>;
  /** Says what a batch of transition events calls for, read against the snapshot they came from. */
  consume(events: readonly TransitionEvent[], snapshot: SnapshotFrame | null): Promise<void>;
}

/** The browser APIs the player uses; the window's by default, fakes in tests. */
export type AudioEnvironment = {
  fetch?: (url: string) => Promise<Response>;
  AudioContext?: new () => AudioContext;
  speechSynthesis?: SpeechSynthesis;
  SpeechSynthesisUtterance?: new (text: string) => SpeechSynthesisUtterance;
  localStorage?: KeyValueStorage;
  /** The URL of `clips.json`; its values resolve against it. */
  clipsUrl?: string;
  /**
   * Whether audio may start without a user gesture. True in the native window: wry, Tauri's
   * webview, enables autoplay by default (on macOS it sets WKWebView's
   * `mediaTypesRequiringUserActionForPlayback` to none). False in a browser, where a context
   * started before a click stays suspended (and Chrome logs a warning), so the player waits for
   * the first gesture there and says early lines through the browser voice.
   */
  canAutoplay?: boolean;
};

export const ENGAGED_KEY = "jarvisHud.engaged";

/** How long the context stays running after its last sound ended, before it is suspended. */
export const IDLE_SUSPEND_MS = 2000;

/** How long a line waits for its context to resume before the browser voice says it instead. */
export const RESUME_WAIT_MS = 1000;

const CHIME_NOTES_HZ = [880, 1320];
const NOTE_GAP_SECONDS = 0.12;
const NOTE_SECONDS = 0.45;
const ATTACK_SECONDS = 0.02;
const PEAK_GAIN = 0.18;
const SILENT_GAIN = 0.0001;
const SPEECH = { lang: "en-GB", rate: 0.95, pitch: 0.85, volume: 1 };
const BRITISH = /^en[-_]GB$/i;
const BUTLER_VOICE = /Daniel|Arthur|Oliver|George|Google UK English Male|Microsoft (Ryan|George)/i;
const UNSUITABLE_VOICE = /female|Kate|Serena|Martha|Susan|Libby|Grandma|Grandpa|Rocko|Eddy|Flo|Reed|Sandy|Shelley/i;

/** The calmest British male voice in `voices`, else any British voice, else null for the default voice. */
export function pickVoice(voices: readonly SpeechSynthesisVoice[]): SpeechSynthesisVoice | null {
  const british = voices.filter((voice) => BRITISH.test(voice.lang));
  return (
    british.find((voice) => BUTLER_VOICE.test(voice.name)) ??
    british.find((voice) => !UNSUITABLE_VOICE.test(voice.name)) ??
    british[0] ??
    null
  );
}

/** The line for `count` new Questions that wait for a decision. */
export function questionLine(count: number): SpokenLine {
  return { key: announcementKey(count), text: questionAnnouncement(count) };
}

/**
 * What a set of transition events calls for, as one announcement (Ruling 44). Each batch
 * that is done says so, by name, then Jarvis going offline (no chime for either); the cards that entered are
 * told by kind, read from the snapshot: a permission prompt and the other Questions as one count,
 * with a chime first. Null when there is nothing to say.
 */
export function announcementOf(events: readonly TransitionEvent[], snapshot: SnapshotFrame | null): Announcement | null {
  const lines: SpokenLine[] = [];
  for (const event of events) {
    if (event.kind === "batch-done") {
      lines.push(batchDoneLine(event.name));
    }
  }
  if (events.some((event) => event.kind === "went-offline")) {
    lines.push(spokenLine("offline"));
  }
  const kinds = events
    .filter((event): event is Extract<TransitionEvent, { kind: "card-entered" }> => event.kind === "card-entered")
    .map(({ questionId }) => kindOf(snapshot, questionId))
    .filter((kind): kind is QuestionKind => kind !== null);
  const permissionCount = kinds.filter((kind) => kind === "permission").length;
  const otherCount = kinds.length - permissionCount;
  const questionLines = [
    ...(permissionCount > 0 ? [spokenLine("permission")] : []),
    ...(otherCount > 0 ? [questionLine(otherCount)] : []),
  ];
  lines.push(...questionLines);
  return lines.length > 0 ? { chime: questionLines.length > 0, lines } : null;
}

function kindOf(snapshot: SnapshotFrame | null, id: QuestionId): QuestionKind | null {
  const question = snapshot && Object.hasOwn(snapshot.state.questions, id) ? snapshot.state.questions[id] : undefined;
  return question?.kind ?? null;
}

async function loadClips(fetchClip: AudioEnvironment["fetch"], clipsUrl: string | undefined): Promise<Record<string, string>> {
  if (!clipsUrl || !fetchClip) {
    return {};
  }
  try {
    const response = await fetchClip(clipsUrl);
    if (!response.ok) {
      return {};
    }
    const entries = Object.entries((await response.json()) as Record<string, unknown>);
    const invalid = entries.filter(([, url]) => typeof url !== "string" || !url.endsWith(".mp4"));
    if (invalid.length > 0) {
      console.error(`clips.json: every value must be an .mp4 path; refused keys: ${invalid.map(([key]) => key).join(", ")}`);
      return {};
    }
    const base = new URL(clipsUrl, globalThis.location?.href ?? "http://localhost/");
    return Object.fromEntries(entries.map(([key, url]) => [key, new URL(String(url), base).href]));
  } catch {
    return {};
  }
}

function defaultEnvironment(): AudioEnvironment {
  if (typeof window === "undefined") {
    return {};
  }
  return {
    fetch: (url) => window.fetch(url),
    AudioContext: window.AudioContext,
    speechSynthesis: window.speechSynthesis,
    SpeechSynthesisUtterance: window.SpeechSynthesisUtterance,
    // A blocked-storage getter throws; the player then keeps the choice for the session only.
    localStorage: safeStorage() ?? undefined,
    clipsUrl: `${import.meta.env.BASE_URL}clips.json`,
    canAutoplay: isTauri(),
  };
}

/** The HUD's one audio player; create it once, outside React. */
export function createAudioPlayer(environment: AudioEnvironment = defaultEnvironment()): AudioPlayer {
  const speech = environment.speechSynthesis;
  const listeners = new Set<() => void>();
  const decodedClips = new Map<string, AudioBuffer>();
  let engaged = readStored(ENGAGED_KEY, environment.localStorage ?? null) !== "false";
  // Whether the browser lets the page play: from launch in the native window, else once a
  // gesture's unlock started the audio context (or, with no Web Audio, ran at all).
  let unlocked = environment.canAutoplay === true;
  const stateNow = (): SoundState => (!engaged ? "off" : unlocked ? "on" : "waiting");
  let told = stateNow();
  /** Tells the listeners, only when the state changed. */
  function tell(): void {
    const next = stateNow();
    if (next === told) {
      return;
    }
    told = next;
    for (const listener of listeners) {
      listener();
    }
  }
  let clips: Promise<Record<string, string>> | null = null;
  let context: AudioContext | null = null;
  let voice: SpeechSynthesisVoice | null = null;
  let chimeEndsAt = 0;
  let playing: AudioBufferSourceNode[] = [];
  let generation = 0;
  /*
   * In the native window the context runs only while something plays (a running one keeps
   * WebKitGTK's audio thread busy, measured there): it rests, suspended, from `IDLE_SUSPEND_MS`
   * after its last sound, and each sound resumes it with no gesture, as the window's autoplay
   * allows. A browser tab's context keeps running after its first gesture, as before: whether a
   * phone browser resumes, with no fresh gesture, a context the page itself suspended is unproven
   * (no device at hand), and a refused resume there would silence every later line.
   * `soundEndsAt`: the context time the last scheduled note or clip ends; `busy`: the calls between
   * their start and their last schedule; `suspending`: the idle suspend not yet settled, which a
   * resume waits for, so a line asked meanwhile ends up running. None of it is `state()`: a
   * resting context is still sound on.
   */
  let soundEndsAt = 0;
  let busy = 0;
  let idleTimer: ReturnType<typeof setTimeout> | null = null;
  let suspending: Promise<void> | null = null;

  /** The player's one context, made at its first use; whenever its state moves, the rest is looked at again. */
  function contextNow(Context: new () => AudioContext): AudioContext {
    if (!context) {
      context = new Context();
      context.onstatechange = restWhenIdle;
    }
    return context;
  }

  /** Suspends the context `IDLE_SUSPEND_MS` after its last scheduled sound ends, unless a call is busy. */
  function restWhenIdle(): void {
    if (idleTimer !== null) {
      clearTimeout(idleTimer);
      idleTimer = null;
    }
    const resting = context;
    if (!resting || busy > 0 || !environment.canAutoplay) {
      return;
    }
    const leftMs = Math.max(0, soundEndsAt - resting.currentTime) * 1000;
    idleTimer = setTimeout(() => {
      idleTimer = null;
      if (busy > 0 || resting.state !== "running") {
        return;
      }
      if (resting.currentTime < soundEndsAt) {
        restWhenIdle();
        return;
      }
      const settled = resting.suspend().then(
        () => undefined,
        () => undefined,
      );
      suspending = settled;
      void settled.then(() => {
        if (suspending === settled) {
          suspending = null;
        }
      });
    }, leftMs + IDLE_SUSPEND_MS);
  }

  /**
   * The running context to play on, resumed after its rest; null while sound is not on, or when it
   * does not run within `RESUME_WAIT_MS` (refused, or no answer), so the line goes to the browser voice.
   */
  async function wake(): Promise<AudioContext | null> {
    if (stateNow() !== "on" || !environment.AudioContext) {
      return null;
    }
    // The native window makes its context at the first sound; a browser's came with its gesture.
    const waking = contextNow(environment.AudioContext);
    if (waking.state === "running" && !suspending) {
      return waking;
    }
    // Only the native window resumes with no gesture; a tab whose context stopped speaks at once.
    if (!environment.canAutoplay) {
      return null;
    }
    const pending = suspending;
    const resumed = (async () => {
      if (pending) {
        await pending;
      }
      if (waking.state !== "running") {
        await waking.resume().catch(() => undefined);
      }
    })();
    let timer: ReturnType<typeof setTimeout> | undefined;
    await Promise.race([resumed, new Promise<void>((done) => (timer = setTimeout(done, RESUME_WAIT_MS)))]);
    clearTimeout(timer);
    return waking.state === "running" ? waking : null;
  }

  const loadVoice = () => {
    voice = speech ? pickVoice(speech.getVoices()) : null;
  };
  if (speech) {
    loadVoice();
    speech.addEventListener("voiceschanged", loadVoice);
  }

  function clipList(): Promise<Record<string, string>> {
    clips ??= loadClips(environment.fetch, environment.clipsUrl);
    return clips;
  }

  function unlock(): Promise<void> {
    if (!engaged) {
      return Promise.resolve();
    }
    if (!environment.AudioContext) {
      unlocked = true;
      tell();
      return Promise.resolve();
    }
    const resuming = contextNow(environment.AudioContext);
    return resuming.resume().then(
      () => {
        if (resuming.state === "running") {
          unlocked = true;
          tell();
          restWhenIdle();
        }
      },
      () => undefined,
    );
  }

  // The native window needs no click and starts no context at launch: `play` makes and resumes it
  // at the first line, so that line is still the recorded clip rather than the browser voice.

  function chime(running: AudioContext): void {
    CHIME_NOTES_HZ.forEach((frequencyHz, index) => {
      playNote(running, frequencyHz, running.currentTime + index * NOTE_GAP_SECONDS);
    });
    chimeEndsAt = running.currentTime + (CHIME_NOTES_HZ.length - 1) * NOTE_GAP_SECONDS + NOTE_SECONDS;
    soundEndsAt = Math.max(soundEndsAt, chimeEndsAt);
  }

  async function play(...lines: SpokenLine[]): Promise<void> {
    // Waiting (a browser before the first gesture): the button says nothing plays, so nothing does,
    // the browser voice neither. The native window is never waiting.
    if (stateNow() !== "on" || lines.length === 0) {
      return;
    }
    generation += 1;
    const own = generation;
    stopClips();
    speech?.cancel();
    busy += 1;
    try {
      // A context that will not run (no Web Audio, or a resume refused) leaves the line to the browser voice.
      const [running, list] = await Promise.all([wake(), clipList()]);
      const urls = lines.map(({ key }) => (key === null ? undefined : list[key]));
      const known = urls.filter((url): url is string => url !== undefined);
      if (running && known.length === urls.length && (await playClips(running, known, own))) {
        return;
      }
      if (own === generation) {
        for (const { text } of lines) {
          speak(text);
        }
      }
    } finally {
      busy -= 1;
      restWhenIdle();
    }
  }

  async function decodedClip(running: AudioContext, url: string): Promise<AudioBuffer> {
    const cached = decodedClips.get(url);
    if (cached) {
      return cached;
    }
    if (!environment.fetch) {
      throw new Error("no fetch");
    }
    const response = await environment.fetch(url);
    const buffer = await running.decodeAudioData(await response.arrayBuffer());
    decodedClips.set(url, buffer);
    return buffer;
  }

  function stopClips(): void {
    for (const source of playing) {
      source.stop();
    }
    playing = [];
  }

  async function playClips(running: AudioContext, urls: string[], own: number): Promise<boolean> {
    let buffers: AudioBuffer[];
    try {
      buffers = await Promise.all(urls.map((url) => decodedClip(running, url)));
    } catch {
      for (const url of urls) {
        decodedClips.delete(url);
      }
      return false;
    }
    if (own !== generation) {
      return true;
    }
    let startAt = Math.max(running.currentTime, chimeEndsAt);
    for (const buffer of buffers) {
      const source = running.createBufferSource();
      source.buffer = buffer;
      source.connect(running.destination);
      source.start(startAt);
      playing.push(source);
      startAt += buffer.duration;
    }
    soundEndsAt = Math.max(soundEndsAt, startAt);
    return true;
  }

  function speak(text: string): void {
    if (!speech || !environment.SpeechSynthesisUtterance) {
      return;
    }
    const utterance = Object.assign(new environment.SpeechSynthesisUtterance(text), SPEECH);
    if (voice) {
      utterance.voice = voice;
    }
    speech.speak(utterance);
  }

  async function chimeAndPlay(...lines: SpokenLine[]): Promise<void> {
    // Its own generation: a mute or a later call during a slow resume takes this chime back.
    generation += 1;
    const own = generation;
    busy += 1;
    try {
      const running = await wake();
      if (running && own === generation && stateNow() === "on") {
        chime(running);
      }
    } finally {
      busy -= 1;
      restWhenIdle();
    }
    return play(...lines);
  }

  return {
    state: stateNow,
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    async setEngaged(next) {
      if (next === engaged) {
        return;
      }
      engaged = next;
      writeStored(ENGAGED_KEY, String(next), environment.localStorage ?? null);
      tell();
      if (next) {
        await unlock();
      } else {
        generation += 1;
        stopClips();
        speech?.cancel();
        // A chime's notes may still be scheduled: the context rests once they ended, as after any sound.
        restWhenIdle();
      }
    },
    unlock,
    play,
    chimeAndPlay,
    consume(events, snapshot) {
      const announcement = announcementOf(events, snapshot);
      if (announcement === null) {
        return Promise.resolve();
      }
      return announcement.chime ? chimeAndPlay(...announcement.lines) : play(...announcement.lines);
    },
  };
}

function playNote(context: AudioContext, frequencyHz: number, startAt: number): void {
  const oscillator = context.createOscillator();
  const envelope = context.createGain();
  oscillator.type = "sine";
  oscillator.frequency.value = frequencyHz;
  envelope.gain.setValueAtTime(0, startAt);
  envelope.gain.linearRampToValueAtTime(PEAK_GAIN, startAt + ATTACK_SECONDS);
  envelope.gain.exponentialRampToValueAtTime(SILENT_GAIN, startAt + NOTE_SECONDS);
  oscillator.connect(envelope).connect(context.destination);
  oscillator.start(startAt);
  oscillator.stop(startAt + NOTE_SECONDS);
}
