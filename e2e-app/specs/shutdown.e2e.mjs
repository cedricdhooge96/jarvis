import { engines, hud, isAlive, parentOf, waitUntil } from "../support.mjs";

describe("the app's end", () => {
  it("leaves no jarvis-engine process behind", async () => {
    await expect(await hud()).toHaveAttribute("data-state", "working");
    const [engine] = engines();
    const shell = parentOf(engine);

    // Ending the session ends the app process, as the OS ending it would; the engine sees
    // stdin close and exits. (Quit from the tray is a manual check.)
    await browser.deleteSession();

    await waitUntil(() => !isAlive(shell), { timeout: 5_000, message: "the shell to end" });
    await waitUntil(() => engines().length === 0, { timeout: 5_000, message: "the engine to end" });
  });
});
