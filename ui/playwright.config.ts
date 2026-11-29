import { createServer } from "node:net";
import { defineConfig, devices } from "@playwright/test";

/** A port the OS has free right now. */
function freePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const server = createServer();
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const address = server.address();
      server.close(() => (typeof address === "object" && address ? resolve(address.port) : reject(new Error("no port"))));
    });
  });
}

/** The worker count `text` names, or undefined when it is not a positive whole number (`4` only: no `0`, `-1`, `2.5`, `4x`, ` `). */
function workerCount(text: string | undefined): number | undefined {
  return text !== undefined && /^[1-9][0-9]*$/.test(text) ? Number(text) : undefined;
}

// Playwright loads this file again in every worker process; the workers inherit the runner's
// environment, so the port is chosen once and every worker reaches the one Vite server.
process.env.JARVIS_E2E_PORT ??= String(await freePort());
const port = Number(process.env.JARVIS_E2E_PORT);

/**
 * Browser e2e over the fixtures (`?fixture=<name>`, Vite dev only): the HUD, the engine banners
 * and the Setup view, driven through `window.__jarvisDev`. The real app is `e2e-app/`.
 */
export default defineConfig({
  testDir: "e2e",
  // Empties the parity spec's shot folders once per run that takes it (`e2e/global-setup.ts`).
  globalSetup: "./e2e/global-setup.ts",
  fullyParallel: true,
  // The workflow sets JARVIS_PW_WORKERS: 4 on a hosted runner, 2 on the shared self-hosted one (the
  // private repository's runner notes, "CPU"). Unset, or not a positive whole number: 2 in CI;
  // local runs keep the default.
  workers: workerCount(process.env.JARVIS_PW_WORKERS) ?? (process.env.CI ? 2 : undefined),
  forbidOnly: Boolean(process.env.CI),
  retries: 0,
  reporter: process.env.CI ? [["list"], ["github"]] : "list",
  outputDir: "../target/playwright",
  use: {
    baseURL: `http://127.0.0.1:${port}`,
    timezoneId: "UTC",
    trace: "retain-on-failure",
  },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"], viewport: { width: 1440, height: 900 } } }],
  webServer: {
    // Not 5173 with its `strictPort`: that port is Tauri's devUrl, and `tauri dev` may hold it.
    command: `npx vite --host 127.0.0.1 --port ${port} --strictPort`,
    url: `http://127.0.0.1:${port}/`,
    reuseExistingServer: false,
    stdout: "pipe",
    timeout: 60_000,
  },
});
