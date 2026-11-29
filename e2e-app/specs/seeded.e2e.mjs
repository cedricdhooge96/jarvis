import { readFileSync } from "node:fs";
import { engines, hud, storePath, waitUntil } from "../support.mjs";

/** The seeded `working` fixture as the HUD shows it. */
async function expectWorkingState() {
  const root = await hud();
  await expect(root).toHaveAttribute("data-state", "working");
  await expect($("[data-testid='hex-acme-demo-101']")).toBeExisting();
  await expect($("[data-testid='hex-acme-demo-112']")).toBeExisting();
  await expect($("[data-testid='question-acme-demo-101-1']")).toBeDisplayed();
  await expect($("[data-testid='engine-status']")).not.toBeExisting();
}

describe("the app, its engine seeded with fixtures/working.json", () => {
  it("loads the window and shows the seeded working state", async () => {
    await expectWorkingState();
    expect(engines()).toHaveLength(1);
  });

  it("shows the same state after a reload, from the same engine (Review Focus 5)", async () => {
    const [engine] = engines();
    await browser.refresh();
    await expectWorkingState();
    // A second `engine_subscribe` replaces the first; the engine is not restarted.
    expect(engines()).toEqual([engine]);
  });

  it("writes the answer doc of a choice click to the engine's store on disk", async () => {
    await $("[data-testid='question-acme-demo-101-1'] [data-action='answer'][data-option='0']").click();

    await expect($("[data-testid='row-acme-demo-101-1']")).toBeDisplayed();
    const answers = await waitUntil(
      () => {
        const store = JSON.parse(readFileSync(storePath(), "utf8"));
        const docs = Object.values(store.inbox).filter((doc) => doc.kind === "answer" && doc.question === "acme-demo-101-1");
        return docs.length > 0 && docs;
      },
      { message: "the answer doc in store.json" },
    );
    expect(answers).toHaveLength(1);
    // Ruling B-T14b: the engine takes an answer as it arrives (Task 7); a rating Question's
    // answer is taken with no note.
    expect(answers[0]).toMatchObject({ kind: "answer", question: "acme-demo-101-1", doneAt: expect.stringMatching(/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$/), note: null });
  });
});
