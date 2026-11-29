import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../../index.css";
import type { ShellApi } from "../../transport/shell";
import { ACTIONS_LABEL } from "../ui/ActionsRow";
import { fakeShell, unmountAll } from "../test-support";
import { QuitSection, type QuitSectionProps } from "./QuitSection";

afterEach(() => {
  unmountAll();
});

/** A promise the test settles by hand. */
function held<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((yes, no) => {
    resolve = yes;
    reject = no;
  });
  return { promise, resolve, reject };
}

/** A shell whose Quit waits until the test settles it, counting each call. */
function heldShell() {
  const quit = held<void>();
  const calls = { about: 0, quit: 0 };
  const shell: ShellApi = {
    ...fakeShell().shell,
    about: () => {
      calls.about += 1;
      return new Promise(() => undefined);
    },
    quit: () => {
      calls.quit += 1;
      return quit.promise;
    },
  };
  return { shell, calls, quit };
}

function mount(fields: Partial<QuitSectionProps> = {}) {
  const notices: (string | null)[] = [];
  const props: QuitSectionProps = {
    role: "desktop",
    shell: fakeShell().shell,
    restart: { restarting: false, restart: () => undefined },
    staged: 0,
    onForget: null,
    onNotice: (text) => notices.push(text),
    ...fields,
  };
  const view = render(<QuitSection {...props} />);
  return { notices, view, props };
}

const section = () => document.querySelector<HTMLElement>("[data-part=quit-section]")!;
const quitButton = () => section().querySelector<HTMLButtonElement>("[data-part=quit] [data-action=quit]")!;
const quitQuestion = () => document.querySelector<HTMLDialogElement>("[data-part=quit-staged-dialog]")!;

describe("Quit on a desktop", () => {
  test("its heading and lead, and the actions under their label: Restart the engine and Quit Jarvis, no facts and no Forget", () => {
    const held = heldShell();
    mount({ shell: held.shell, onForget: () => undefined });

    expect(within(section()).getByRole("heading", { name: "Quit" })).toBeTruthy();
    expect(within(section()).getByText("The two ways to stop what is running. Each acts at once.")).toBeTruthy();
    const actions = within(section()).getByRole("group", { name: ACTIONS_LABEL });
    expect(within(actions).getByText("Restart the engine")).toBeTruthy();
    expect(within(actions).getByText("Workers keep running; the workspace is picked up again. Remote tabs reconnect.")).toBeTruthy();
    expect(within(actions).getByText("Quit Jarvis")).toBeTruthy();
    expect(within(actions).getByText("Stops the engine and the Remote HUD. Closing the window does not quit.")).toBeTruthy();
    expect(quitButton()).not.toBeNull();
    expect(section().querySelector("[data-action=restart-engine]")).not.toBeNull();
    expect(section().querySelector("[data-action=forget-device]")).toBeNull();
    expect(section().querySelector("[data-part=about-facts]")).toBeNull();
    // The facts are About's: Quit asks the shell for no path.
    expect(held.calls.about).toBe(0);
  });

  test("Restart asks the HUD's restart; while it waits it reads Restarting…, and a press then sends nothing", async () => {
    let pressed = 0;
    mount({ restart: { restarting: false, restart: () => (pressed += 1) } });
    await userEvent.click(section().querySelector<HTMLButtonElement>("[data-action=restart-engine]")!);
    unmountAll();
    mount({ restart: { restarting: true, restart: () => (pressed += 1) } });
    const restart = section().querySelector<HTMLButtonElement>("[data-action=restart-engine]")!;

    // A press while it waits: the browser's click, as Playwright waits for an enabled button.
    fireEvent.click(restart);

    expect([restart.textContent, restart.getAttribute("aria-disabled")]).toEqual(["Restarting…", "true"]);
    expect(pressed).toBe(1);
  });

  test("a Quit the shell refuses goes to the notice, and the button can be pressed again", async () => {
    const held = heldShell();
    const { notices } = mount({ shell: held.shell });
    const quit = quitButton();

    await userEvent.click(quit);
    const quitting = quit.textContent;
    await act(async () => held.quit.reject("the engine did not stop"));

    expect(quitting).toBe("Quitting…");
    expect(notices).toEqual(["Jarvis could not quit: the engine did not stop"]);
    expect([quit.textContent, quit.getAttribute("aria-disabled")]).toEqual(["Quit", null]);
    await userEvent.click(quit);
    expect(held.calls.quit).toBe(2);
  });

  test("Quit with staged changes asks first: Cancel keeps the app and the changes, Quit quits", async () => {
    const held = heldShell();
    mount({ shell: held.shell, staged: 2 });

    await userEvent.click(quitButton());

    expect(quitQuestion().open).toBe(true);
    expect(within(quitQuestion()).getByText("Quit and lose 2 changes?")).toBeTruthy();
    expect(held.calls.quit).toBe(0);
    await userEvent.click(quitQuestion().querySelector<HTMLElement>("[data-action=cancel]")!);
    expect([quitQuestion().open, held.calls.quit]).toEqual([false, 0]);

    await userEvent.click(quitButton());
    await userEvent.click(quitQuestion().querySelector<HTMLElement>("[data-action=confirm]")!);
    expect([quitQuestion().open, held.calls.quit]).toEqual([false, 1]);
  });

  test("Quit with one staged change names one change", async () => {
    mount({ staged: 1 });

    await userEvent.click(quitButton());

    expect(screen.getByText("Quit and lose 1 change?")).toBeTruthy();
  });

  test("a press on Quit while it quits does not ask again, though changes are still staged", async () => {
    const held = heldShell();
    mount({ shell: held.shell, staged: 2 });
    await userEvent.click(quitButton());
    await userEvent.click(quitQuestion().querySelector<HTMLElement>("[data-action=confirm]")!);

    // Quitting… is aria-disabled: the browser's click still reaches it.
    fireEvent.click(quitButton());

    expect([quitButton().textContent, quitQuestion().open, held.calls.quit]).toEqual(["Quitting…", false, 1]);
  });

  test("an Apply that settles under the Quit question drops it: nothing is left to lose, and nothing quits", async () => {
    const held = heldShell();
    const { view, props } = mount({ shell: held.shell, staged: 2 });
    await userEvent.click(quitButton());
    expect(quitQuestion().open).toBe(true);

    view.rerender(<QuitSection {...props} staged={0} />);

    expect([quitQuestion().open, screen.queryByRole("dialog", { name: /^Quit and lose/ }), held.calls.quit]).toEqual([false, null, 0]);
  });

  test("Escape on the Quit question closes it and quits nothing", async () => {
    const held = heldShell();
    mount({ shell: held.shell, staged: 2 });
    await userEvent.click(quitButton());

    await userEvent.keyboard("{Escape}");

    await waitFor(() => expect(quitQuestion().open).toBe(false));
    expect(held.calls.quit).toBe(0);
  });
});

describe("Sign out on a remote tab (Review Focus 5)", () => {
  test("its heading and lead, Forget alone: no Restart and no Quit", () => {
    mount({ role: "remote", shell: null, onForget: () => undefined });

    expect(within(section()).getByRole("heading", { name: "Sign out" })).toBeTruthy();
    expect(within(section()).getByText("This browser's way out. It acts at once.")).toBeTruthy();
    expect(section().querySelector("[data-action=forget-device]")).not.toBeNull();
    expect(section().querySelector("[data-action=restart-engine]")).toBeNull();
    expect(section().querySelector("[data-part=quit]")).toBeNull();
    expect(section().querySelector("[data-action=quit]")).toBeNull();
  });

  test("Forget this device's token asks first; Cancel forgets nothing, Forget signs the tab out", async () => {
    let forgot = 0;
    mount({ role: "remote", shell: null, onForget: () => (forgot += 1) });
    const actions = within(section()).getByRole("group", { name: ACTIONS_LABEL });
    const forget = section().querySelector<HTMLButtonElement>("[data-action=forget-device]")!;

    expect(within(actions).getByText("Forget this device's token")).toBeTruthy();
    expect(within(actions).getByText("Signs this browser out. The desktop still lists this device until it is revoked there.")).toBeTruthy();
    await userEvent.click(forget);
    const asked = screen.getByRole("dialog", { name: "Forget this device's token?" });
    await userEvent.click(within(asked).getByRole("button", { name: "Cancel" }));
    const afterCancel = forgot;
    await waitFor(() => expect(document.activeElement).toBe(forget));
    await userEvent.click(forget);
    await userEvent.click(within(screen.getByRole("dialog", { name: "Forget this device's token?" })).getByRole("button", { name: "Forget" }));

    expect(afterCancel).toBe(0);
    expect(forgot).toBe(1);
  });

  test("Escape on the question forgets nothing", async () => {
    let forgot = 0;
    mount({ role: "remote", shell: null, onForget: () => (forgot += 1) });

    await userEvent.click(section().querySelector<HTMLButtonElement>("[data-action=forget-device]")!);
    const asked = screen.getByRole("dialog", { name: "Forget this device's token?" }) as HTMLDialogElement;
    await userEvent.keyboard("{Escape}");

    await waitFor(() => expect(asked.open).toBe(false));
    expect(forgot).toBe(0);
  });

  test("with no sign-out to call, no Forget shows", () => {
    mount({ role: "remote", shell: null, onForget: null });

    expect(section().querySelector("[data-action=forget-device]")).toBeNull();
  });
});
