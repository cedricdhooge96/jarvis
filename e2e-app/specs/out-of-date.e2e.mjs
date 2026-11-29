import { engineLogLines, engines, enginesSeenFor, hud } from "../support.mjs";

describe("an engine of another protocol (--protocol 1)", () => {
  it("shows 'engine out of date' and is not restarted", async () => {
    await hud();
    const banner = await $("[data-testid='engine-status']");
    await expect(banner).toHaveAttribute("data-state", "out-of-date", { wait: 20_000 });
    await expect(banner).toHaveText(expect.stringContaining("ENGINE OUT OF DATE"), { ignoreCase: true });

    // Past the first two restart waits (1 and 5 s): no engine is started again.
    const seen = await enginesSeenFor(7_000);
    expect(seen.size).toBe(0);
    expect(engines()).toHaveLength(0);
    // Each engine run logs its exit reason once; one line means one run.
    expect(engineLogLines().filter((line) => line.includes("protocol mismatch"))).toHaveLength(1);
    await expect(banner).toHaveAttribute("data-state", "out-of-date");
  });
});
