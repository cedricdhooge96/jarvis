import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  // Tauri's devUrl is http://localhost:5173; a taken port must fail, not move.
  server: {
    port: 5173,
    strictPort: true,
    // `?fixture=<name>` reads ../fixtures/*.json, outside this package's root.
    fs: { allow: [".", "../fixtures"] },
  },
  // The CSP's `default-src 'self'` has no `data:`: inlined assets (small font subsets) would be
  // blocked, so every asset ships as a file.
  build: { assetsInlineLimit: 0 },
  clearScreen: false,
});
