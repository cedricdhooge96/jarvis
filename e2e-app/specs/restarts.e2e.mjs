import { engines, enginesSeenFor, hud, isAlive, recordBannerStates, takeBannerStates, waitForEngineBack, waitUntil } from "../support.mjs";

const banner = () => $("[data-testid='engine-status']");

describe("the engine supervisor, on the real engine", () => {
  it("stops after four kills within the backoff window, and Restart brings the engine back", async () => {
    await expect(await hud()).toHaveAttribute("data-state", "working");
    await recordBannerStates();

    for (let kill = 1; kill <= 4; kill += 1) {
      // Each kill hits a running engine that answered `hello`: the banner is gone.
      await waitForEngineBack();
      const [engine] = await waitUntil(() => engines().length === 1 && engines(), { message: `engine ${kill}` });
      await takeBannerStates();
      process.kill(engine, "SIGKILL");
      await waitUntil(() => !isAlive(engine), { message: `engine ${kill} to end` });
      if (kill < 4) {
        // After the wait (1, 5, then 15 s) a new engine runs, and the banner went through
        // `restarting` back to none.
        await waitUntil(() => engines().some((pid) => pid !== engine), { timeout: 30_000, message: `restart ${kill}` });
        await waitForEngineBack();
        const states = await takeBannerStates();
        expect(states).toContain("restarting");
        expect(states.at(-1)).toBe("ready");
      }
    }

    await expect(banner()).toHaveAttribute("data-state", "stopped", { wait: 10_000 });
    await expect(banner()).toHaveText(expect.stringContaining("ENGINE STOPPED"), { ignoreCase: true });
    // No fifth engine is started.
    expect((await enginesSeenFor(2_000)).size).toBe(0);

    await $("[data-action='engine-restart']").click();

    await waitForEngineBack({ timeout: 20_000 });
    expect(engines()).toHaveLength(1);
    await expect(await hud()).toHaveAttribute("data-state", "working");
  });
});
