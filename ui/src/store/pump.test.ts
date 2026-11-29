import { describe, expect, test, vi } from "vitest";
import type { Request } from "../protocol/generated/Request";
import { FixtureTransport, loadFixture } from "../transport/fixture";
import { createMotion } from "./motion";
import { pumpEvents, type EventConsumer, type PageEnvironment } from "./pump";
import { createStore } from "./store";
import type { TransitionEvent } from "./transitions";

/** A page the test hides and shows by hand. */
function fakePage(hidden = false) {
  let isHidden = hidden;
  const page: PageEnvironment = { isHidden: () => isHidden };
  return {
    page,
    setHidden(next: boolean) {
      isHidden = next;
    },
  };
}

/** A consumer that records the batches it was handed. */
function recorder(whileHidden: boolean) {
  const batches: TransitionEvent[][] = [];
  const consumer: EventConsumer = { whileHidden, consume: (events) => void batches.push(events) };
  return { batches, consumer };
}

const apply = (req: string, patch: unknown): Request => ({ type: "dev.apply", req, patch });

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

/** One microtask tick: a drain queued before it has run, nothing scheduled later has. */
async function microtask(): Promise<void> {
  await Promise.resolve();
}

async function settle(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 0));
}

describe("pumpEvents", () => {
  test("a snapshot's batch reaches every consumer in the same task, before the next paint", async () => {
    // The motion a snapshot calls for (a row folding in) must render with the view that shows
    // it: a frame later, the row would mount at rest and collapse under a press that began on
    // it. The transport's `relay` is a plain call here, so the drain is awaited by one microtask.
    const transport = new FixtureTransport(loadFixture("working"));
    const store = createStore(transport);
    const audio = recorder(true);
    const motion = recorder(false);
    pumpEvents(store, [audio.consumer, motion.consumer], fakePage().page);

    transport.apply({ questions: { "run-7": choice } });
    expect(motion.batches).toEqual([]);
    await microtask();

    expect(audio.batches).toHaveLength(1);
    expect(audio.batches[0]).toContainEqual({ kind: "card-entered", questionId: "run-7" });
    expect(motion.batches).toEqual(audio.batches);
  });

  test("frames that land in one task make one batch", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const store = createStore(transport);
    const audio = recorder(true);
    pumpEvents(store, [audio.consumer], fakePage().page);

    transport.apply({ questions: { "run-7": choice } });
    transport.apply({ questions: { "run-8": choice } });
    await microtask();

    expect(audio.batches).toHaveLength(1);
    expect(audio.batches[0]?.filter((event) => event.kind === "card-entered")).toHaveLength(2);
  });

  test("a throwing consumer does not stop the audio of the same batch", async () => {
    const store = createStore(new FixtureTransport(loadFixture("working")));
    const errors = vi.spyOn(console, "error").mockImplementation(() => {});
    const failing: EventConsumer = {
      whileHidden: false,
      consume: () => {
        throw new Error("the motion slice broke");
      },
    };
    const audio = recorder(true);
    pumpEvents(store, [failing, audio.consumer], fakePage().page);

    await store.send(apply("a", { questions: { "run-7": choice } }));
    await settle();
    expect(audio.batches).toHaveLength(1);
    expect(errors).toHaveBeenCalledTimes(1);
    expect(String(errors.mock.calls[0]?.[1])).toMatch(/the motion slice broke/);

    // The next batch reaches both again.
    await store.send(apply("b", { questions: { "run-8": choice } }));
    await settle();
    expect(audio.batches).toHaveLength(2);
    expect(errors).toHaveBeenCalledTimes(2);
  });

  test("pumpEvents hands nothing on when no event happened", async () => {
    const store = createStore(new FixtureTransport(loadFixture("working")));
    const audio = recorder(true);
    pumpEvents(store, [audio.consumer], fakePage().page);
    await settle();
    expect(audio.batches).toEqual([]);
  });

  test("pump drains audio while the document is hidden, and keeps no motion for it", async () => {
    // The window hides to the tray: a Question asked then is still spoken, but no flip or card
    // motion is kept for a page nobody sees, so none replays on show.
    const store = createStore(new FixtureTransport(loadFixture("working")));
    const fake = fakePage(true);
    const audio = recorder(true);
    const motion = recorder(false);
    pumpEvents(store, [audio.consumer, motion.consumer], fake.page);
    await store.send(apply("a", { questions: { "run-7": choice } }));
    await settle();

    expect(audio.batches).toHaveLength(1);
    expect(audio.batches[0]).toContainEqual({ kind: "card-entered", questionId: "run-7" });
    expect(motion.batches).toEqual([]);

    // Shown again, the next batch reaches every consumer.
    fake.setHidden(false);
    await store.send(apply("b", { questions: { "run-8": choice } }));
    await settle();
    expect(audio.batches).toHaveLength(2);
    expect(motion.batches).toEqual([audio.batches[1]]);
  });

  test("the page's own hidden flag is read by default", async () => {
    vi.stubGlobal("document", { hidden: true });
    try {
      const store = createStore(new FixtureTransport(loadFixture("working")));
      const audio = recorder(true);
      const motion = recorder(false);
      pumpEvents(store, [audio.consumer, motion.consumer]);
      await store.send(apply("a", { questions: { "run-7": choice } }));
      await settle();

      expect(audio.batches).toHaveLength(1);
      expect(motion.batches).toEqual([]);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  test("a stopped pump drains nothing", async () => {
    const transport = new FixtureTransport(loadFixture("working"));
    const store = createStore(transport);
    const audio = recorder(true);
    const stop = pumpEvents(store, [audio.consumer], fakePage().page);
    stop();
    transport.apply({ questions: { "run-7": choice } });
    await settle();
    expect(audio.batches).toEqual([]);
  });
});

describe("createMotion", () => {
  test("a flipped cell, an entered card and a folded card each move for their keyframe's length", () => {
    const timers: [() => void, number][] = [];
    const motion = createMotion((callback, ms) => void timers.push([callback, ms]));
    let told = 0;
    motion.subscribe(() => (told += 1));
    motion.note([
      { kind: "cell-flipped", itemId: "acme-demo-101", word: "WORKING" },
      { kind: "card-entered", questionId: "q-1" },
      { kind: "card-folded", questionId: "q-2" },
      { kind: "questions-announced", count: 1 },
    ]);
    const now = motion.getSnapshot();
    expect([...now.flipping]).toEqual(["acme-demo-101"]);
    expect([...now.entering]).toEqual(["q-1"]);
    expect([...now.folding]).toEqual(["q-2"]);
    expect(told).toBe(1);
    expect(timers.map(([, ms]) => ms)).toEqual([300, 250, 250]);

    for (const [callback] of timers) {
      callback();
    }
    const after = motion.getSnapshot();
    expect([after.flipping.size, after.entering.size, after.folding.size]).toEqual([0, 0, 0]);
  });

  test("events without motion leave the snapshot as it was", () => {
    const motion = createMotion(() => {});
    const before = motion.getSnapshot();
    motion.note([{ kind: "batch-done", name: "epic #40" }]);
    expect(motion.getSnapshot()).toBe(before);
  });
});
