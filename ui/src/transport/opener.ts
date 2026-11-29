import { isTauri } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";

/** Opens a link outside the HUD. */
export type OpenLink = (url: string) => void;

/**
 * Opens `url` in the default browser: through the opener plugin inside the Tauri window (spec
 * §3; the capability lets any http or https link open in the default browser, and nothing runs on this machine), so the webview never
 * navigates away from the HUD. In a plain browser (the fixture transport, Vite dev) there is no
 * plugin, so it opens a new tab.
 */
export const openLink: OpenLink = (url) => {
  if (isTauri()) {
    openUrl(url).catch((error: unknown) => {
      console.error(`could not open ${url}:`, error);
    });
    return;
  }
  window.open(url, "_blank", "noopener");
};
