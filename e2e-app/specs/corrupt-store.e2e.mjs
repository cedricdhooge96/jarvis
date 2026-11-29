import { readFileSync } from "node:fs";
import { CORRUPT_STORE } from "../scenarios.mjs";
import { engineLogLines, engines, enginesSeenFor, hud, storePath } from "../support.mjs";

describe("a corrupt store.json at start (Review Focus 2)", () => {
  it("shows 'stopped' naming the file and the reason, and leaves its bytes as they were", async () => {
    await hud();
    const banner = await $("[data-testid='engine-status']");
    await expect(banner).toHaveAttribute("data-state", "stopped", { wait: 20_000 });
    const text = await banner.getText();
    expect(text).toContain(storePath());
    expect(text).toContain("unreadable");

    // Exit 4 is not restarted.
    const seen = await enginesSeenFor(7_000);
    expect(seen.size).toBe(0);
    expect(engines()).toHaveLength(0);
    // Each engine run logs its exit reason once; one line means one run.
    expect(engineLogLines().filter((line) => line.includes("unreadable"))).toHaveLength(1);
    expect(readFileSync(storePath(), "utf8")).toBe(CORRUPT_STORE);
  });
});
