import { Channel, invoke } from "@tauri-apps/api/core";
import { MAX_BYTES } from "../model/attachments";
import type { UpdateStatus } from "../model/settings/update";

/**
 * The shell's own commands, apart from the engine's frames: what the engine banner asks of it.
 * A command that fails rejects with the string the shell or Tauri sends. A remote tab (the
 * gateway's `WebTransport`) has no shell: the HUD's `shell: ShellApi | null` is null there, and
 * that is the role fact (Ruling RB-11), with no second `isRemote`.
 */
export interface ShellApi {
  /** Restarts the engine after it stopped (the banner's Restart); its progress arrives as engine statuses. */
  restartEngine(): Promise<void>;
  /** Quits the app as the tray's Quit does, the engine stopped first (Settings' Quit, Ruling RB-24). */
  quit(): Promise<void>;
  /** The desktop's data folder and log file, from Tauri's own resolvers (About, spec S7). */
  about(): Promise<AboutPaths>;
  /**
   * Listens for clicks on the shell's notifications (spec item 4): `listener` gets the clicked Question's id, once per
   * click; the shell has shown the window already. Returns what stops listening. A remote tab has no shell, so no click.
   */
  onNotificationClick(listener: (question: string) => void): () => void;
  /**
   * Listens for the shell's word on its window (Ruling R26, D8): `true` shown, `false` hidden to the tray or minimised;
   * the current word at once, then each change. Returns what stops listening. A remote tab has no shell.
   */
  onWindowView(listener: (shown: boolean) => void): () => void;
  /** Whether a new Question raises an OS notification: the user's choice the shell keeps in `prefs.json` (Ruling I-2). */
  notifications(): Promise<boolean>;
  /** Turns OS notifications on or off; rejects with `"io"` when the shell cannot keep the choice, which is then unchanged. */
  setNotifications(on: boolean): Promise<void>;
  /**
   * The clipboard's picture as a pasted screenshot's file (`image.png`), null when it holds none: a paste WebKitGTK
   * hands the page with nothing in it (`pasteAsksTheShell`). Rejects with a sentence when the shell cannot read it.
   */
  clipboardImage(): Promise<File | null>;
  /** Whether a newer release is out (the shell's `update_check`, read with no token); a failed call rejects with why. */
  updateCheck(): Promise<UpdateStatus>;
  /**
   * Installs the newer release and restarts the app (`update_install`): only on the user's click, which asks first while a
   * Run is live. Rejects with why nothing was installed; on success the app restarts.
   */
  updateInstall(): Promise<void>;
  /**
   * Opens a sign-in's address (a `ToolAction.url`) in the desktop's browser through the shell's own command
   * `open_sign_in` (D7, P5-C9): it opens the exact sign-in addresses only (P5-R13, Task 14) and refuses any other: this
   * rejects then, with why, and the tool row says so beside its command to copy.
   */
  openSignIn(url: string): Promise<void>;
}

/** The name and type a browser gives a pasted screenshot. */
const PASTED_IMAGE = { name: "image.png", type: "image/png" } as const;

/** The sentence for a refusal of `clipboard_image`: its bare wire code (`too_large`, `io`). */
function clipboardRefusal(error: unknown): Error {
  const code = refusalText(error);
  return new Error(code === "too_large" ? `the pasted image is larger than ${MAX_BYTES / (1024 * 1024)} MiB` : "the clipboard could not be read", {
    cause: error,
  });
}

/**
 * The shell's `clipboard_image`: the PNG's bare bytes (`tauri::ipc::Response`, as `asset_get`), none as an empty
 * answer (a PNG is never empty).
 */
async function clipboardImage(): Promise<File | null> {
  let bytes: ArrayBuffer;
  try {
    bytes = await invoke<ArrayBuffer>("clipboard_image");
  } catch (error) {
    throw clipboardRefusal(error);
  }
  return bytes.byteLength === 0 ? null : new File([bytes], PASTED_IMAGE.name, { type: PASTED_IMAGE.type });
}

/** Where the desktop keeps its data and its log: the shell's `app_about`. */
export type AboutPaths = { dataDir: string; logPath: string };

type ClickListener = (question: string) => void;

/** Who listens for notification clicks now. */
const clickListeners = new Set<ClickListener>();
/** The page's one channel for notification clicks, opened by the first listener and kept for the page's life. */
let clickChannel: Channel<string> | null = null;
/** A click that came while no one listened (a remount), handed to the next listener once. */
let unheardClick: string | null = null;

function heard(question: string): void {
  if (clickListeners.size === 0) {
    unheardClick = question;
    return;
  }
  for (const listener of [...clickListeners]) {
    listener(question);
  }
}

/**
 * The shell's `notification_clicks_subscribe`: one channel per page, never one per listener, so a listener that comes and
 * goes never takes the click the shell held for the page (it sends a click that came before the subscribe once, at it).
 */
function onNotificationClick(listener: ClickListener): () => void {
  clickListeners.add(listener);
  if (unheardClick !== null) {
    const question = unheardClick;
    unheardClick = null;
    listener(question);
  }
  if (!clickChannel) {
    subscribeClicks(true);
  }
  return () => {
    clickListeners.delete(listener);
  };
}

/** How long a failed subscribe waits before its one retry. */
const CLICKS_RETRY_MS = 2_000;

/**
 * Opens the page's click channel. A failed subscribe leaves no channel; when `retry`, it is tried once more after
 * `CLICKS_RETRY_MS` for the listeners there then, and a second failure waits for the next listener: never a loop.
 */
function subscribeClicks(retry: boolean): void {
  const channel = new Channel<string>(heard);
  clickChannel = channel;
  invoke("notification_clicks_subscribe", { channel }).catch((error: unknown) => {
    console.error("notification_clicks_subscribe failed", error);
    if (clickChannel !== channel) {
      return;
    }
    clickChannel = null;
    if (retry) {
      setTimeout(() => {
        if (!clickChannel && clickListeners.size > 0) {
          subscribeClicks(false);
        }
      }, CLICKS_RETRY_MS);
    }
  });
}

type ViewListener = (shown: boolean) => void;

/** Who listens for the window's word, the page's one channel for it, and the last word heard. */
const viewListeners = new Set<ViewListener>();
let viewChannel: Channel<boolean> | null = null;
let lastView: boolean | null = null;

/**
 * The shell's `window_view_subscribe` (Ruling R26): one channel per page, opened by the first listener; the shell sends
 * the window's word at the subscribe and at each change. A later listener gets the last word at once. A failed subscribe
 * leaves the page on its own visibility (said in the console), and the next listener tries again.
 */
function onWindowView(listener: ViewListener): () => void {
  viewListeners.add(listener);
  if (lastView !== null) {
    listener(lastView);
  }
  if (!viewChannel) {
    const channel = new Channel<boolean>((shown) => {
      lastView = shown;
      for (const each of [...viewListeners]) {
        each(shown);
      }
    });
    viewChannel = channel;
    invoke("window_view_subscribe", { channel }).catch((error: unknown) => {
      console.error("window_view_subscribe failed", error);
      if (viewChannel === channel) {
        viewChannel = null;
      }
    });
  }
  return () => {
    viewListeners.delete(listener);
  };
}

/** The shell's commands over Tauri IPC. */
export const tauriShell: ShellApi = {
  restartEngine: () => invoke<void>("engine_restart"),
  quit: () => invoke<void>("app_quit"),
  about: () => invoke<AboutPaths>("app_about"),
  onNotificationClick,
  onWindowView,
  notifications: () => invoke<boolean>("notifications_get"),
  setNotifications: (on) => invoke<void>("notifications_set", { on }),
  clipboardImage,
  updateCheck: () => invoke<UpdateStatus>("update_check"),
  updateInstall: () => invoke<void>("update_install"),
  openSignIn: openSignInAddress,
};

/**
 * The one place a sign-in address leaves the HUD (P5-R13, P5-C9): the shell's `open_sign_in`, which opens only the
 * exact sign-in addresses (checked in Rust, `shell/src/sign_in.rs`) and rejects any other with why. Never the opener
 * plugin, whose scope is the window's wide one for the QA links.
 */
function openSignInAddress(url: string): Promise<void> {
  return invoke<void>("open_sign_in", { url });
}

/** The text of a shell refusal: Tauri rejects a command's `Err(String)` with that string. */
export function refusalText(error: unknown): string {
  if (typeof error === "string") {
    return error;
  }
  return error instanceof Error ? error.message : "unknown error";
}
