import "@fontsource/chakra-petch/400.css";
import "@fontsource/chakra-petch/500.css";
import "@fontsource/chakra-petch/600.css";
import "@fontsource/orbitron/500.css";
import "@fontsource/orbitron/700.css";
import "@fontsource/share-tech-mono/400.css";
import { isTauri } from "@tauri-apps/api/core";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { startHud, type HudParts } from "./boot";
import { App } from "./components/App";
import { PairGate } from "./components/PairScreen";
import { systemClock } from "./store/clock";
import { tauriShell } from "./transport/shell";
import { TauriTransport } from "./transport/tauri";
import { WebTransport, type PairingPort } from "./transport/web";
import "./index.css";

/** The HUD's parts, and in a remote tab the pairing its pair screen asks of. */
type Startup = { parts: HudParts; pairing: PairingPort | null };

/**
 * In development, `?fixture=<name>` runs the HUD on an in-memory engine (see `fixtureStartup`;
 * `&role=remote` as a paired remote tab, `&pair` behind its pair screen).
 * The import is dynamic and behind `import.meta.env.DEV`, so a release build carries no fixture
 * and no dev hook. Otherwise the Tauri window speaks to its shell, and a plain browser (a page
 * the engine's gateway served) to the gateway's socket, with no shell (spec §5.4).
 */
async function startup(): Promise<Startup> {
  const params = new URLSearchParams(window.location.search);
  const fixtureName = params.get("fixture");
  if (import.meta.env.DEV && fixtureName !== null) {
    const { fixtureStartup } = await import("./dev");
    return fixtureStartup(fixtureName, params);
  }
  if (isTauri()) {
    return { parts: { transport: new TauriTransport(), clock: systemClock(), shell: tauriShell }, pairing: null };
  }
  const web = new WebTransport();
  return { parts: { transport: web, clock: systemClock(), shell: null, onForget: () => web.forget() }, pairing: web };
}

const container = document.getElementById("root");
if (container) {
  // The transport, the store, the event pump and the audio player are created once, outside React.
  // A startup that fails (an unknown `?fixture=`), or a `startHud` that throws, shows why as text,
  // not an empty window. (React 19 reports a render error through the root, not to this chain.)
  startup()
    .then(({ parts, pairing }) => {
      const hud = startHud(parts);
      const app = (
        <App store={hud.store} clock={hud.clock} motion={hud.motion} player={hud.player} shell={hud.shell} alert={hud.alert} assets={hud.assets} onForget={hud.onForget} />
      );
      createRoot(container).render(<StrictMode>{pairing ? <PairGate pairing={pairing}>{app}</PairGate> : app}</StrictMode>);
    })
    .catch((error: unknown) => {
      container.textContent = error instanceof Error ? error.message : String(error);
    });
}
