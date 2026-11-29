import { act, screen } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test, vi } from "vitest";
import { mountApp, nextFrames, openSettings, settingsDialog, unmountAll } from "./test-support";

/*
 * Settings' view is built for an open dialog only: a shut dialog reads none of it, and a busy batch sends many
 * snapshots a minute. The App has no test seam, so this file counts `settingsViewOf` calls from outside it.
 */
const built = vi.hoisted(() => ({ count: 0 }));
vi.mock("../model/settings/view", async (importOriginal) => {
  const original = await importOriginal<typeof import("../model/settings/view")>();
  return {
    ...original,
    settingsViewOf: (...args: Parameters<typeof original.settingsViewOf>) => {
      built.count += 1;
      return original.settingsViewOf(...args);
    },
  };
});

afterEach(unmountAll);

/** One snapshot more: the HUD state changes, as a batch's progress does. */
async function nextSnapshot(app: ReturnType<typeof mountApp>, text: string): Promise<void> {
  await act(async () => app.transport.apply({ questions: { "run-7": { kind: "choice", item: null, question: text, recommended: "A", evidence: "", options: ["A", "B"], draft: null, askedAt: "2026-10-30T10:00:00.000Z" } } }));
  await nextFrames();
}

test("a shut Settings builds no view for new snapshots; an open one follows each", async () => {
  const app = mountApp();
  await screen.findByTestId("hive");
  await nextFrames();

  const shut = built.count;
  await nextSnapshot(app, "First?");
  await nextSnapshot(app, "Second?");
  expect(built.count).toBe(shut);

  await openSettings();
  const opened = built.count;
  expect(opened).toBeGreaterThan(shut);
  await nextSnapshot(app, "Third?");
  expect(built.count).toBeGreaterThan(opened);

  await userEvent.keyboard("{Escape}");
  expect(settingsDialog().open).toBe(false);
  const closed = built.count;
  await nextSnapshot(app, "Fourth?");
  expect(built.count).toBe(closed);
});
