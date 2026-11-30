import { defineConfig, devices } from "@playwright/test";

/**
 * The gateway e2e (Ruling RB-14, spec §6): a real `jarvis-engine` on the fakes, its gateway
 * serving the production build of `ui/dist`, and Chromium as the remote client: on loopback
 * (`gateway.spec.ts`) or through the fake Tailscale (`tailscale.spec.ts`). No Vite: the global
 * setup builds the UI. One engine per spec file, so the cases are serial in one worker.
 * Needs `cargo build -p jarvis-engine -p testkit --bins --locked` first (`docs/dev-env.md`).
 */
export default defineConfig({
  testDir: "e2e-gateway",
  globalSetup: "./e2e-gateway/global-setup.ts",
  fullyParallel: false,
  workers: 1,
  forbidOnly: Boolean(process.env.CI),
  retries: 0,
  // The batch to gh-17's permission Question takes about 15 s on the fakes, the restart a few more.
  timeout: 120_000,
  reporter: process.env.CI ? [["list"], ["github"]] : "list",
  outputDir: "../target/playwright-gateway",
  use: {
    timezoneId: "UTC",
    trace: "retain-on-failure",
  },
  projects: [
    {
      name: "chromium",
      use: {
        ...devices["Desktop Chrome"],
        viewport: { width: 1440, height: 900 },
        // The fake tailnet's DNS name (`tailscale.spec.ts`) is this machine: Chromium reaches the
        // fake Tailscale's proxy at `http://desk.tail-example.invalid:<its port>`, as a device of
        // the tailnet reaches the desktop's serve address.
        launchOptions: { args: ["--host-resolver-rules=MAP desk.tail-example.invalid 127.0.0.1"] },
      },
    },
  ],
});
