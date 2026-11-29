import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import type { Channel } from "@tauri-apps/api/core";
import type { ShellApi } from "./shell";

type Internals = { runCallback: (id: number, data: unknown) => void };

/**
 * The shell's notification clicks, faked through `@tauri-apps/api/mocks`: `notification_clicks_subscribe` keeps the
 * channel, and `click` sends a Question's id down it the way the Rust side does, with its index. Its first `failures`
 * subscribes are refused; `attempts` counts them all.
 */
class FakeClicks {
  readonly subscribes: Channel<string>[] = [];
  attempts = 0;
  #index = 0;

  constructor(failures = 0) {
    mockIPC((cmd, args) => {
      if (cmd === "notification_clicks_subscribe") {
        this.attempts += 1;
        if (this.attempts <= failures) {
          throw new Error("the shell refused the subscribe");
        }
        this.subscribes.push((args as { channel: Channel<string> }).channel);
      }
      return null;
    });
  }

  click(question: string): void {
    const channel = this.subscribes.at(-1);
    if (!channel) {
      throw new Error("no channel subscribed");
    }
    (window as unknown as { __TAURI_INTERNALS__: Internals }).__TAURI_INTERNALS__.runCallback(channel.id, { index: this.#index, message: question });
    this.#index += 1;
  }
}

/** A fresh `tauriShell`: its click channel is the page's, so each test loads the module anew. */
async function freshShell(): Promise<ShellApi> {
  vi.resetModules();
  return (await import("./shell")).tauriShell;
}

beforeEach(() => {
  vi.stubGlobal("window", globalThis);
});

afterEach(() => {
  clearMocks();
  vi.unstubAllGlobals();
});

describe("tauriShell's notifications choice (spec item 10)", () => {
  test("notifications reads the shell's choice through notifications_get", async () => {
    const shell = await freshShell();
    const asked: string[] = [];
    mockIPC((cmd) => {
      asked.push(cmd);
      return cmd === "notifications_get" ? false : null;
    });

    await expect(shell.notifications()).resolves.toBe(false);
    expect(asked).toEqual(["notifications_get"]);
  });

  test("setNotifications hands the choice to notifications_set", async () => {
    const shell = await freshShell();
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      return null;
    });

    await shell.setNotifications(false);
    expect(calls).toEqual([{ cmd: "notifications_set", args: { on: false } }]);
  });

  test("a choice the shell cannot keep rejects with its code", async () => {
    const shell = await freshShell();
    mockIPC(() => {
      throw "io";
    });

    await expect(shell.setNotifications(true)).rejects.toBe("io");
  });
});

describe("tauriShell.clipboardImage (a picture WebKitGTK leaves out of the paste)", () => {
  test("the shell's PNG bytes come back as a pasted screenshot's file, image.png", async () => {
    const shell = await freshShell();
    const asked: string[] = [];
    mockIPC((cmd) => {
      asked.push(cmd);
      return new Uint8Array([0x89, 0x50, 0x4e, 0x47]).buffer;
    });

    const file = await shell.clipboardImage();

    expect(asked).toEqual(["clipboard_image"]);
    expect([file?.name, file?.type, file?.size]).toEqual(["image.png", "image/png", 4]);
  });

  test("an empty answer is no picture on the clipboard", async () => {
    const shell = await freshShell();
    mockIPC(() => new ArrayBuffer(0));

    await expect(shell.clipboardImage()).resolves.toBeNull();
  });

  test("a picture over the limit rejects with a sentence, not the bare code", async () => {
    const shell = await freshShell();
    mockIPC(() => {
      throw "too_large";
    });

    await expect(shell.clipboardImage()).rejects.toThrow("the pasted image is larger than 20 MiB");
  });

  test("a clipboard that did not read rejects with a sentence", async () => {
    const shell = await freshShell();
    mockIPC(() => {
      throw "io";
    });

    await expect(shell.clipboardImage()).rejects.toThrow("the clipboard could not be read");
  });
});

describe("tauriShell.onNotificationClick (spec item 4)", () => {
  test("a click with a Question's id reaches the HUD's listener once", async () => {
    const shell = await freshShell();
    const fake = new FakeClicks();
    const heard: string[] = [];
    shell.onNotificationClick((question) => heard.push(question));
    await vi.waitFor(() => expect(fake.subscribes).toHaveLength(1));

    fake.click("acme-demo-101-1");

    expect(heard).toEqual(["acme-demo-101-1"]);
  });

  test("the page subscribes once, however many listeners come", async () => {
    const shell = await freshShell();
    const fake = new FakeClicks();
    const first: string[] = [];
    const second: string[] = [];
    shell.onNotificationClick((question) => first.push(question));
    shell.onNotificationClick((question) => second.push(question));
    await vi.waitFor(() => expect(fake.subscribes).toHaveLength(1));

    fake.click("acme-demo-101-1");

    expect(fake.subscribes).toHaveLength(1);
    expect([first, second]).toEqual([["acme-demo-101-1"], ["acme-demo-101-1"]]);
  });

  test("a listener that stopped hears nothing more", async () => {
    const shell = await freshShell();
    const fake = new FakeClicks();
    const gone: string[] = [];
    const stays: string[] = [];
    const stop = shell.onNotificationClick((question) => gone.push(question));
    shell.onNotificationClick((question) => stays.push(question));
    await vi.waitFor(() => expect(fake.subscribes).toHaveLength(1));

    stop();
    fake.click("acme-demo-101-1");

    expect([gone, stays]).toEqual([[], ["acme-demo-101-1"]]);
  });

  test("a click while no one listens goes to the next listener once (a remount)", async () => {
    const shell = await freshShell();
    const fake = new FakeClicks();
    const stop = shell.onNotificationClick(() => {});
    await vi.waitFor(() => expect(fake.subscribes).toHaveLength(1));
    stop();

    fake.click("acme-demo-101-1");
    const remounted: string[] = [];
    shell.onNotificationClick((question) => remounted.push(question));
    const later: string[] = [];
    shell.onNotificationClick((question) => later.push(question));

    expect([remounted, later]).toEqual([["acme-demo-101-1"], []]);
    expect(fake.subscribes).toHaveLength(1);
  });

  describe("a failed subscribe", () => {
    beforeEach(() => {
      vi.useFakeTimers();
      vi.spyOn(console, "error").mockImplementation(() => {});
    });

    afterEach(() => {
      vi.useRealTimers();
      vi.restoreAllMocks();
    });

    test("is tried again once for the listeners there, with no new listener", async () => {
      const shell = await freshShell();
      const fake = new FakeClicks(1);
      const heard: string[] = [];
      shell.onNotificationClick((question) => heard.push(question));

      await vi.advanceTimersByTimeAsync(5_000);
      fake.click("acme-demo-101-1");

      expect(fake.attempts).toBe(2);
      expect(heard).toEqual(["acme-demo-101-1"]);
    });

    test("that fails again is not tried in a loop: the next listener tries", async () => {
      const shell = await freshShell();
      const fake = new FakeClicks(Number.POSITIVE_INFINITY);
      shell.onNotificationClick(() => {});

      await vi.advanceTimersByTimeAsync(60_000);
      expect(fake.attempts).toBe(2);

      shell.onNotificationClick(() => {});
      await vi.advanceTimersByTimeAsync(0);
      expect(fake.attempts).toBe(3);
    });

    test("is not tried again once no one listens", async () => {
      const shell = await freshShell();
      const fake = new FakeClicks(1);
      const stop = shell.onNotificationClick(() => {});
      stop();

      await vi.advanceTimersByTimeAsync(5_000);

      expect(fake.attempts).toBe(1);
    });
  });
});

describe("tauriShell.onWindowView (Ruling R26)", () => {
  test("one subscribe per page; each listener hears the shell's words, a later one the last word at once", async () => {
    const shell = await freshShell();
    const channels: Channel<boolean>[] = [];
    mockIPC((cmd, args) => {
      if (cmd === "window_view_subscribe") {
        channels.push((args as { channel: Channel<boolean> }).channel);
      }
      return null;
    });
    const first: boolean[] = [];
    shell.onWindowView((shown) => first.push(shown));
    await vi.waitFor(() => expect(channels).toHaveLength(1));
    const internals = (window as unknown as { __TAURI_INTERNALS__: Internals }).__TAURI_INTERNALS__;
    internals.runCallback(channels[0]!.id, { index: 0, message: true });
    internals.runCallback(channels[0]!.id, { index: 1, message: false });
    expect(first).toEqual([true, false]);
    const second: boolean[] = [];
    const stop = shell.onWindowView((shown) => second.push(shown));
    expect(second).toEqual([false]);
    stop();
    internals.runCallback(channels[0]!.id, { index: 2, message: true });
    expect([first, second, channels.length]).toEqual([[true, false, true], [false], 1]);
  });
});

describe("tauriShell.openSignIn (P5-R13, P5-C9)", () => {
  test("a sign-in address goes to the shell's open_sign_in, never the opener plugin, and a refusal rejects with its reason", async () => {
    const shell = await freshShell();
    const calls: { cmd: string; args: unknown }[] = [];
    mockIPC((cmd, args) => {
      calls.push({ cmd, args });
      if ((args as { url?: string }).url === "https://github.com/someone/page") {
        throw "Jarvis opens only a tool's own sign-in page; copy the command instead";
      }
      return null;
    });

    await shell.openSignIn("https://github.com/login/device");
    expect(calls).toEqual([{ cmd: "open_sign_in", args: { url: "https://github.com/login/device" } }]);
    await expect(shell.openSignIn("https://github.com/someone/page")).rejects.toBe(
      "Jarvis opens only a tool's own sign-in page; copy the command instead",
    );
  });
});
