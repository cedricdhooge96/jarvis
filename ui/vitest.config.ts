import { defineConfig, mergeConfig } from "vitest/config";
import { playwright } from "@vitest/browser-playwright";
import viteConfig from "./vite.config.ts";

export default mergeConfig(
  viteConfig,
  defineConfig({
    // `vite.config.ts` holds the dev server to its port for Tauri's devUrl; the browser tests' server
    // inherits that, and a second run on the machine (another checkout, a second CI job on the same
    // runner) then fails on "Port 63315 is already in use". Their port may move.
    server: { strictPort: false },
    test: {
      restoreMocks: true,
      projects: [
        {
          extends: true,
          test: {
            name: "node",
            environment: "node",
            include: ["src/*.test.ts", "src/{transport,store,model,audio}/**/*.test.ts"],
          },
        },
        {
          extends: true,
          test: {
            name: "browser",
            include: ["src/components/**/*.test.{ts,tsx}", "src/hooks/**/*.test.{ts,tsx}"],
            browser: {
              enabled: true,
              // The HUD's loops and arrivals sit in `prefers-reduced-motion: no-preference` (index.css),
              // and a browser takes the machine's choice: GitHub's Windows Server runner turns
              // animations off, so Chromium there said "reduce" and GateRing's crawl and PlanCard's
              // glow read `none`. The motion preference is fixed here, so no host decides it; a test
              // of reduced motion emulates it (HexCell, StepStrip) and puts this value back.
              provider: playwright({ contextOptions: { reducedMotion: "no-preference" } }),
              headless: true,
              instances: [{ browser: "chromium" }],
            },
          },
        },
      ],
    },
  }),
);
