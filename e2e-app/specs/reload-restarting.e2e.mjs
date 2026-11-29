import { engines, hud, isAlive, waitUntil } from "../support.mjs";

const banner = () => $("[data-testid='engine-status']");

/** Kills the running engine once it has answered `hello` (no banner), and waits for it to end. */
async function killEngine() {
  await expect(banner()).not.toBeExisting({ wait: 30_000 });
  const [engine] = await waitUntil(() => engines().length === 1 && engines(), { message: "a running engine" });
  process.kill(engine, "SIGKILL");
  await waitUntil(() => !isAlive(engine), { message: "the engine to end" });
}

describe("a reload while the engine restarts", () => {
  it("shows the restarting status only, with no stale snapshot, then the state again", async () => {
    await expect(await hud()).toHaveAttribute("data-state", "working");
    // The third exit of a count waits 15 s before the restart: the reload and the checks
    // below fit well inside it.
    await killEngine();
    await killEngine();
    await killEngine();
    await expect(banner()).toHaveAttribute("data-state", "restarting");

    await browser.refresh();

    // The banner first, so the page has its status; only then is "booting" a finding: the
    // ended generation's snapshot was not sent, so there is no Run.
    await expect(banner()).toHaveAttribute("data-state", "restarting", { wait: 10_000 });
    await expect(await hud()).toHaveAttribute("data-state", "booting");
    await expect($("[data-testid='hex-acme-demo-101']")).not.toBeExisting();
    expect(engines()).toHaveLength(0);

    await expect(banner()).not.toBeExisting({ wait: 30_000 });
    await expect(await hud()).toHaveAttribute("data-state", "working");
  });
});
